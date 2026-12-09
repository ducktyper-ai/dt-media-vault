# Go archive planner

The first Go command, `media-vault plan`, reads an admitted ingest
directory and inspects proposed paths under a separate archive root. It
writes a digest-pinned JSON plan to stdout. It reports full BLAKE3 content
identities, retained duplicate observations, file and byte totals, and
destination copy, reuse, or conflict decisions.

## Root admission

Pass canonical absolute directory paths, trusted device numbers, and
logical IDs. Each root must already contain a regular
`.media-vault-root` file with its exact logical ID and one newline.
The planner checks markers and devices and never creates them. Runtime
admits the actual volume configuration. A missing mount or a mismatch
fails before a plan is emitted. Device numbers identify the current mount,
so Runtime must readmit them after remount. The root marker and the
device/inode ancestry of the opened directories must also match.

```sh
media-vault plan --ingest "$INGEST_ROOT" --ingest-id "$INGEST_ID" \
  --ingest-device "$INGEST_DEVICE" --archive "$ARCHIVE_ROOT" \
  --archive-id "$ARCHIVE_ID" --archive-device "$ARCHIVE_DEVICE" \
  --device "$RECORDING_DEVICE" --date "$RECORDING_DATE" --project "$PROJECT_ID"
```

The last three flags carry known batch metadata. Leave them out when
unknown. An empty scan or a conflict produces an incomplete plan and a
nonzero exit. Relative source paths are preserved as observations. Target
paths use a portable stem, a full digest, and device and date directories.
Existing case-folded or Unicode-equivalent destination names are reported
as conflicts. Regular AppleDouble and .DS_Store files are reported as
skipped, with their source bytes retained. The scan treats a file whose
identity, size, modification time, or change time shifts as unresolved.
The intended NAS backend still needs qualification of those read signals.
The plan digest is SHA-256 over the compact JSON encoding of the inner
plan object in its defined field order.

## Verification and scope

`make verify` on the admitted Darwin ARM64 worker runs the synthetic Go
tests, builds the cgo-disabled CLI, and verifies Mach-O architecture and
system-only imports before the help smoke check. It then runs the Rust layout
tests, which need `cargo`. The approved imports are
libSystem, `/usr/lib/libresolv.9.dylib`, and public Apple system frameworks. The existing
Python sources and their retired gate remain behavior reference.

Set `ZEO_ROOT` to the host's shared root directory before running the
gate. It must be an existing, writable, canonical absolute path. The gate
keeps temporary files in `tmp`, Go caches in `cache`, and its job
directories in `jobs` under that root, and refuses a symlink at any of
those levels.

[Catalog contract files](catalog/CATALOG-V1-CONTRACT.txt) carry the exact
agreed draft schema and fixture. Catalog query, staging, verified
copy application follow in later review phases.

## Build the planner

With `ZEO_ROOT` set, on a Darwin ARM64 host and from a clean checkout:

```sh
make build
```

The binary is kept in `$ZEO_ROOT/cache/media-vault/<commit>/` and reused
while its recorded SHA-256 still matches. It is unsigned and is not a
release.

## Build a release candidate

From the repository root on the admitted Darwin ARM64 ENG-UK worker,
run as the unprivileged gate account without sudo.

```sh
make release-candidate
```

The target runs the full Go gate and packages the exact executable that
passed. The printed candidate path is in a new directory under
`$ZEO_ROOT/jobs`. The archive contains `media-vault` and `LICENSE`.
The adjacent `.sha256` file records the archive digest. This target stages a
candidate for review. Release publication and deployment require approval.
