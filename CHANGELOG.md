# Changelog

## Unreleased

- Added `media-vault plan`, a read-only Go command that hashes ingest files,
  reports duplicate observations and destination conflicts, and writes a
  digest-pinned JSON plan.
- Added the Darwin ARM64 Go verification gate. It runs synthetic tests, checks
  the native binary and its system imports, and runs the CLI help smoke test.
- Added the draft catalog v1 contract and synthetic fixtures.
- Breaking for gate runners: `make verify` and `make release-candidate` now
  require `ZEO_ROOT`. Scratch files, Go caches and release candidates are kept
  under that directory instead of `/tmp` and the default Go caches.
- Added `make build`: one unsigned planner build per commit under
  `$ZEO_ROOT/cache/media-vault`. It is not a signed release.
- Breaking for gate runners: `make verify` now also runs the Rust layout
  tests, so it needs `cargo`. Cargo state stays under `ZEO_ROOT`.
- The Rust layout port now names an empty source as the Go planner does.
- `make setup` now requires `ZEO_ROOT` and keeps the uv cache, uv-managed
  Python and temporary files under it.

Legacy Python NAS workflow targets remain disabled. The Go planner reports
proposed actions and leaves the source and archive files intact.
