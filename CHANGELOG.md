# Changelog

## Unreleased

- Added `media-vault plan`, a read-only Go command that hashes ingest files,
  reports duplicate observations and destination conflicts, and writes a
  digest-pinned JSON plan.
- Added the Darwin ARM64 Go verification gate. It runs synthetic tests, checks
  the native binary and its system imports, and runs the CLI help smoke test.
- Added the draft catalog v1 contract and synthetic fixtures.

Legacy Python NAS workflow targets remain disabled. The Go planner reports
proposed actions and leaves the source and archive files intact.
