//! Converts a labeled corpus into fingerprints for the training tools.
//!
//! Usage: `fingerprint_corpus <corpus> <features> <labels>`.
//!
//! The corpus is a sequence of records: a little-endian `u32` payload length,
//! one label byte, and the payload. For every record whose payload has a
//! window, the `FINGERPRINT_LEN` features of the first window are appended to
//! `<features>` and the label byte to `<labels>`. Using the library's own
//! extractor keeps the training features identical to the features seen at
//! inference.
//!
//! The metadata of the features goes to `<features>.meta`, one `key value`
//! pair on each line: `layout_version`, the fingerprint layout version of the
//! library, and `library_requirement`, `^` the version of the library. The
//! training tools write both into the model they train on the features. The
//! file is published last, after staging and flushing all three outputs.
//! Outputs must be distinct regular files (or absent) in stable, trusted
//! directories. Existing outputs are replaced, never opened for truncation.
//! See `docs/design.md` for the publication and directory trust contract.

use std::env;
use std::fs::{self, File, Metadata};
use std::io::{self, BufWriter, Read, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use blackhash::VERSION;
use blackhash::fingerprint::{LAYOUT_VERSION, fingerprints};
use blackhash::version::VersionReq;
use tempfile::NamedTempFile;

fn invalid_output(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn same_file(left: &Metadata, right: &Metadata) -> bool {
    (left.dev(), left.ino()) == (right.dev(), right.ino())
}

// Resolve parents, not final entries: following a final symlink would hide an
// invalid destination. Parents must remain stable and trusted for the entire
// operation; this is not a sandbox for concurrently replaced directories.
fn output_paths(input: &Metadata, features: &Path, labels: &Path) -> io::Result<[PathBuf; 3]> {
    let mut metadata = features.as_os_str().to_os_string();
    metadata.push(".meta");
    let paths = [
        features.to_path_buf(),
        labels.to_path_buf(),
        metadata.into(),
    ];
    let mut resolved = Vec::with_capacity(3);
    let mut existing = Vec::with_capacity(3);
    for path in paths {
        let name = path
            .file_name()
            .ok_or_else(|| invalid_output("output must name a file"))?;
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let path = parent.canonicalize()?.join(name);
        let file = match fs::symlink_metadata(&path) {
            Ok(file) if file.is_file() => Some(file),
            Ok(_) => {
                return Err(invalid_output(
                    "output must be a regular file, not a link or directory",
                ));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        if resolved.contains(&path)
            || file.as_ref().is_some_and(|file| {
                same_file(input, file) || existing.iter().any(|other| same_file(other, file))
            })
        {
            return Err(invalid_output("input and outputs must be distinct files"));
        }
        resolved.push(path);
        if let Some(file) = file {
            existing.push(file);
        }
    }
    Ok([resolved.remove(0), resolved.remove(0), resolved.remove(0)])
}

struct StagedOutputs {
    paths: [PathBuf; 3],
    files: [NamedTempFile; 3],
}

impl StagedOutputs {
    fn prepare(corpus: &[u8], paths: [PathBuf; 3]) -> io::Result<(Self, u64)> {
        let temporary = |path: &Path| {
            // output_paths always supplies an absolute path with a parent.
            NamedTempFile::new_in(
                path.parent()
                    .ok_or_else(|| invalid_output("output has no parent"))?,
            )
        };
        let mut features = temporary(&paths[0])?;
        let mut labels = temporary(&paths[1])?;
        let mut metadata = temporary(&paths[2])?;
        let written = convert(
            corpus,
            &mut BufWriter::new(features.as_file_mut()),
            &mut BufWriter::new(labels.as_file_mut()),
        )?;
        write!(
            metadata.as_file_mut(),
            "layout_version {LAYOUT_VERSION}\nlibrary_requirement {}\n",
            VersionReq::caret(&VERSION)
        )?;
        metadata.as_file_mut().flush()?;
        Ok((
            Self {
                paths,
                files: [features, labels, metadata],
            },
            written,
        ))
    }

    fn publish(self) -> io::Result<()> {
        // Staging errors leave the old complete set intact. Once publication
        // starts, no old marker may describe a mixture of old and new data.
        match fs::remove_file(&self.paths[2]) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        for (file, path) in self.files.into_iter().zip(self.paths) {
            // persist replaces the directory entry, without following a final
            // symlink or truncating an inode that may have other hard links.
            file.persist(path).map_err(|error| error.error)?;
        }
        Ok(())
    }
}

fn run(corpus: &Path, features: &Path, labels: &Path) -> io::Result<u64> {
    let mut input = File::open(corpus)?;
    let paths = output_paths(&input.metadata()?, features, labels)?;
    let mut corpus = Vec::new();
    input.read_to_end(&mut corpus)?;
    let (staged, written) = StagedOutputs::prepare(&corpus, paths)?;
    staged.publish()?;
    Ok(written)
}

fn convert(corpus: &[u8], features: &mut impl Write, labels: &mut impl Write) -> io::Result<u64> {
    let invalid = |message| io::Error::new(io::ErrorKind::InvalidData, message);
    let mut rest = corpus;
    let mut written = 0;
    while !rest.is_empty() {
        let (header, tail) = rest
            .split_at_checked(5)
            .ok_or_else(|| invalid("truncated record header"))?;
        let len = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
        let len = usize::try_from(len).map_err(|_| invalid("record is too long"))?;
        let (payload, tail) = tail
            .split_at_checked(len)
            .ok_or_else(|| invalid("truncated record payload"))?;
        rest = tail;
        if let Some(fingerprint) = fingerprints(payload).next_window() {
            features.write_all(fingerprint.as_array())?;
            labels.write_all(&header[4..])?;
            written += 1;
        }
    }
    features.flush()?;
    labels.flush()?;
    Ok(written)
}

fn main() -> ExitCode {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let [corpus, features, labels] = arguments.as_slice() else {
        eprintln!("usage: fingerprint_corpus <corpus> <features> <labels>");
        return ExitCode::from(2);
    };
    let result = run(Path::new(corpus), Path::new(features), Path::new(labels));
    match result {
        Ok(written) => {
            println!("{written}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("fingerprint_corpus: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
#[path = "fingerprint_corpus/tests.rs"]
mod tests;
