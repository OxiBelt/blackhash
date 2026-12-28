use super::*;
use std::os::unix::fs::{PermissionsExt, symlink};
use tempfile::{TempDir, tempdir};

struct Fixture {
    directory: TempDir,
    input: PathBuf,
    outputs: [PathBuf; 3],
}

impl Fixture {
    fn new(corpus: &[u8]) -> Self {
        let directory = tempdir().unwrap();
        let input = directory.path().join("corpus.bin");
        fs::write(&input, corpus).unwrap();
        let outputs = ["data.x", "data.y", "data.x.meta"].map(|name| directory.path().join(name));
        Self {
            directory,
            input,
            outputs,
        }
    }

    fn run(&self) -> io::Result<u64> {
        run(&self.input, &self.outputs[0], &self.outputs[1])
    }

    fn old_outputs(&self) {
        for path in &self.outputs {
            fs::write(path, b"old output").unwrap();
        }
    }

    fn assert_old_outputs(&self) {
        for path in &self.outputs {
            assert_eq!(fs::read(path).unwrap(), b"old output");
        }
    }

    fn stage(&self) -> StagedOutputs {
        let paths = output_paths(
            &fs::metadata(&self.input).unwrap(),
            &self.outputs[0],
            &self.outputs[1],
        )
        .unwrap();
        StagedOutputs::prepare(&fs::read(&self.input).unwrap(), paths)
            .unwrap()
            .0
    }

    fn entries(&self) -> usize {
        fs::read_dir(self.directory.path()).unwrap().count()
    }
}

fn record(payload: &[u8], label: u8) -> Vec<u8> {
    let mut result = u32::try_from(payload.len()).unwrap().to_le_bytes().to_vec();
    result.push(label);
    result.extend(payload);
    result
}

#[test]
fn normal_bytes_counts_and_private_modes() {
    let payload = b"ordinary corpus sample";
    let mut corpus = record(payload, 7);
    corpus.extend(record(b"", 0));
    let fixture = Fixture::new(&corpus);
    assert_eq!(fixture.run().unwrap(), 1);
    assert_eq!(
        fs::read(&fixture.outputs[0]).unwrap(),
        fingerprints(payload).next_window().unwrap().as_array()
    );
    assert_eq!(fs::read(&fixture.outputs[1]).unwrap(), [7]);
    let expected = format!(
        "layout_version {LAYOUT_VERSION}\nlibrary_requirement {}\n",
        VersionReq::caret(&VERSION)
    );
    assert_eq!(fs::read_to_string(&fixture.outputs[2]).unwrap(), expected);
    for path in &fixture.outputs {
        assert_eq!(
            fs::metadata(path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    assert_eq!(fixture.entries(), 4);
}

#[test]
fn empty_corpus_replaces_complete_outputs() {
    let fixture = Fixture::new(&[]);
    fixture.old_outputs();
    assert_eq!(fixture.run().unwrap(), 0);
    assert!(fs::read(&fixture.outputs[0]).unwrap().is_empty());
    assert!(fs::read(&fixture.outputs[1]).unwrap().is_empty());
    assert!(
        fs::read_to_string(&fixture.outputs[2])
            .unwrap()
            .starts_with("layout_version ")
    );
    assert_eq!(fixture.entries(), 4);
}

#[test]
fn truncated_records_preserve_previous_complete_outputs_and_clean_staging() {
    for suffix in [&[1, 2][..], &[4, 0, 0, 0, 1, b'a'][..]] {
        let mut corpus = record(b"valid first sample", 1);
        corpus.extend(suffix);
        let fixture = Fixture::new(&corpus);
        fixture.old_outputs();
        let error = fixture.run().unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(!error.to_string().contains("valid first sample"));
        fixture.assert_old_outputs();
        assert_eq!(fixture.entries(), 4);
    }
}

#[test]
fn rejects_final_links_including_dangling_links_without_touching_targets() {
    for destination in 0..3 {
        for dangling in [false, true] {
            let fixture = Fixture::new(&[]);
            fixture.old_outputs();
            let sentinel = fixture.directory.path().join("sentinel");
            if !dangling {
                fs::write(&sentinel, b"preserve me").unwrap();
            }
            fs::remove_file(&fixture.outputs[destination]).unwrap();
            symlink(&sentinel, &fixture.outputs[destination]).unwrap();
            assert_eq!(
                fixture.run().unwrap_err().kind(),
                io::ErrorKind::InvalidInput
            );
            assert!(
                fs::symlink_metadata(&fixture.outputs[destination])
                    .unwrap()
                    .is_symlink()
            );
            if dangling {
                assert!(!sentinel.exists());
            } else {
                assert_eq!(fs::read(&sentinel).unwrap(), b"preserve me");
            }
            for (index, path) in fixture.outputs.iter().enumerate() {
                if index != destination {
                    assert_eq!(fs::read(path).unwrap(), b"old output");
                }
            }
        }
    }
}

#[test]
fn legacy_partial_entry_is_not_opened_or_removed() {
    let fixture = Fixture::new(&[]);
    let sentinel = fixture.directory.path().join("sentinel");
    fs::write(&sentinel, b"preserve me").unwrap();
    let partial = fixture.directory.path().join("data.x.meta.partial");
    symlink(&sentinel, &partial).unwrap();
    fixture.run().unwrap();
    assert_eq!(fs::read(&sentinel).unwrap(), b"preserve me");
    assert_eq!(fs::read_link(&partial).unwrap(), sentinel);
    assert_eq!(fixture.entries(), 6);
}

#[test]
fn replacement_leaves_unrelated_hardlink_contents_unchanged() {
    for destination in 0..3 {
        let fixture = Fixture::new(&[]);
        let sentinel = fixture.directory.path().join("sentinel");
        fs::write(&sentinel, b"preserve me").unwrap();
        fs::hard_link(&sentinel, &fixture.outputs[destination]).unwrap();
        fixture.run().unwrap();
        assert_eq!(fs::read(&sentinel).unwrap(), b"preserve me");
        assert!(!same_file(
            &fs::metadata(&sentinel).unwrap(),
            &fs::metadata(&fixture.outputs[destination]).unwrap()
        ));
    }
}

#[test]
fn rejects_directories_for_every_output_before_mutation() {
    for destination in 0..3 {
        let fixture = Fixture::new(&[]);
        fixture.old_outputs();
        fs::remove_file(&fixture.outputs[destination]).unwrap();
        fs::create_dir(&fixture.outputs[destination]).unwrap();
        assert_eq!(
            fixture.run().unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(fixture.entries(), 4);
    }
}

#[test]
fn rejects_input_aliases_by_path_and_inode() {
    for destination in 0..3 {
        let fixture = Fixture::new(b"input sentinel");
        fs::hard_link(&fixture.input, &fixture.outputs[destination]).unwrap();
        assert_eq!(
            fixture.run().unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(fs::read(&fixture.input).unwrap(), b"input sentinel");
    }
    let fixture = Fixture::new(&[]);
    assert!(run(&fixture.input, &fixture.input, &fixture.outputs[1]).is_err());
    assert!(run(&fixture.input, &fixture.outputs[0], &fixture.input).is_err());
}

#[test]
fn rejects_output_aliases_including_missing_paths_and_metadata() {
    let fixture = Fixture::new(&[]);
    assert!(run(&fixture.input, &fixture.outputs[0], &fixture.outputs[0]).is_err());
    assert!(run(&fixture.input, &fixture.outputs[0], &fixture.outputs[2]).is_err());
    let alias = fixture.directory.path().join("./data.x");
    assert!(run(&fixture.input, &fixture.outputs[0], &alias).is_err());
    for (left, right) in [(0, 1), (0, 2), (1, 2)] {
        let fixture = Fixture::new(&[]);
        fs::write(&fixture.outputs[left], b"old output").unwrap();
        fs::hard_link(&fixture.outputs[left], &fixture.outputs[right]).unwrap();
        assert!(fixture.run().is_err());
        assert_eq!(fs::read(&fixture.outputs[left]).unwrap(), b"old output");
    }
}

#[test]
fn supports_separate_output_parents_and_input_symlink() {
    let fixture = Fixture::new(&[]);
    let other = tempdir().unwrap();
    let input_link = fixture.directory.path().join("input-link");
    symlink(&fixture.input, &input_link).unwrap();
    assert_eq!(
        run(
            &input_link,
            &fixture.outputs[0],
            &other.path().join("labels")
        )
        .unwrap(),
        0
    );
}

#[test]
fn failed_staging_cleans_owned_files_and_preserves_complete_outputs() {
    let fixture = Fixture::new(&[]);
    fixture.old_outputs();
    let mut paths = fixture.outputs.clone();
    paths[1] = fixture.directory.path().join("missing/labels");
    assert!(StagedOutputs::prepare(&[], paths).is_err());
    fixture.assert_old_outputs();
    assert_eq!(fixture.entries(), 4);
}

#[test]
fn failed_publication_never_leaves_a_completion_marker() {
    for failed_file in 0..3 {
        let fixture = Fixture::new(&[]);
        fixture.old_outputs();
        let staged = fixture.stage();
        // Deterministic filesystem failure at each rename, without timing or
        // permission assumptions about the UID running the test.
        fs::remove_file(staged.files[failed_file].path()).unwrap();
        assert!(staged.publish().is_err());
        assert!(!fixture.outputs[2].exists());
        assert_eq!(fixture.entries(), 3);
    }
}

#[test]
fn failed_marker_removal_preserves_data_and_cleans_staging() {
    let fixture = Fixture::new(&[]);
    fixture.old_outputs();
    let staged = fixture.stage();
    fs::remove_file(&fixture.outputs[2]).unwrap();
    fs::create_dir(&fixture.outputs[2]).unwrap();
    assert!(staged.publish().is_err());
    for path in &fixture.outputs[..2] {
        assert_eq!(fs::read(path).unwrap(), b"old output");
    }
    assert_eq!(fixture.entries(), 4);
}

struct FailingWriter {
    flush: bool,
}

impl Write for FailingWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.flush {
            Ok(bytes.len())
        } else {
            Err(io::Error::other("write failed"))
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        Err(io::Error::other("flush failed"))
    }
}

#[test]
fn conversion_propagates_errors_from_both_writes_and_flushes() {
    let corpus = record(b"ordinary corpus sample", 1);
    for flush in [false, true] {
        assert!(convert(&corpus, &mut FailingWriter { flush }, &mut Vec::new()).is_err());
        assert!(convert(&corpus, &mut Vec::new(), &mut FailingWriter { flush }).is_err());
    }
}
