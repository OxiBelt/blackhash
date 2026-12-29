# Changelog

Release notes are maintained here. Each version section is used verbatim for its GitHub release.

## 0.1.0

This is the first stable release of `blackhash`, a Linux library for Rust
1.100.0 and later. Add `blackhash = "0.1.0"` to your dependencies.

- Use `Detector::new().detect(input)` for per-category scores and flags.
  Choose the fast, balanced, thorough, or strict preset, or supply your
  own model and thresholds. Evaluate decisions on representative traffic.
  Synthetic detection rates cannot establish that an input is safe.
- The library selects a dot-product kernel at runtime on x86-64, AArch64,
  and RISC-V 64, with a scalar fallback. Linux s390x is unsupported.
- Optional features provide asynchronous detection (`tokio`), model
  training (`train`), build-script training (`build`), and offline model
  evaluation (`evasion`).

### Upgrading from the betas

From `string2fingerprint`, rename the dependency and Rust paths to
`blackhash` and change the `STRING2FINGERPRINT_` build variable prefix to
`BLACKHASH_`. From `blackhash` beta.2, update the dependency version.
The public library API, fingerprint layout, and bundled model parameters
are unchanged from beta.2.

Check saved models with `model_info` built against the target library.
An exact beta requirement excludes the stable version. After verifying
compatibility, use `Model::from_bytes_with_library_requirement` to
restate the requirement and save a new copy.

### Tooling changes since 0.1.0-beta.2

- The corpus converter stages outputs and publishes metadata last.
  Use a private output directory and one writer per output set.
- The training and replay scripts require owned work roots with mode
  `0700` outside the checkout. Move reviewed regular files from shared
  work directories into fresh private roots.
- Docker checks now compare deterministic outputs across Debian and
  Alpine on x86-64 and Arm64.

## 0.1.0-beta.2

- Renamed the crate from `string2fingerprint` to `blackhash`. Replace
  `string2fingerprint::` paths with `blackhash::` and the
  `STRING2FINGERPRINT_*` build variables with `BLACKHASH_*`. Model files are
  unchanged.

## 0.1.0-beta.1

- Initial public beta release.
