# string2fingerprint (deprecated)

`string2fingerprint` has been renamed to
[`blackhash`](https://crates.io/crates/blackhash). This crate receives no
further changes. It only re-exports `blackhash`, so that code written for the
old name keeps building.

Replace the dependency:

```toml
[dependencies]
blackhash = "0.1.0-beta.2"
```

Then replace `string2fingerprint::` with `blackhash::` in paths, and the
`STRING2FINGERPRINT_*` build variables with `BLACKHASH_*`. Model files are
unchanged.

The source is at <https://github.com/OxiBelt/blackhash>.
