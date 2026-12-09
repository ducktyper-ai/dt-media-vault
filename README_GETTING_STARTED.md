# Try the Media Vault Go planner

Use disposable files to run the read-only planner and inspect its JSON output.
The source checkout is the current distribution. `make release-candidate`
stages a Darwin ARM64 archive for review; no release is published yet.

## Verify and build from source

Runtime runs this block from the repository root on the admitted Darwin ARM64
ENG-UK worker, as its unprivileged gate account, without sudo. Use the Go
version specified in `go.mod` and the dependencies pinned by `go.sum`.
`make verify` also needs `cargo` for the Rust layout tests.

Set `ZEO_ROOT` first, to an existing writable directory given as a canonical
absolute path. Builds, caches and the demo files stay under it. Run from a
clean checkout.

```bash
(
  set -eu
  make verify
  make build
  planner="$ZEO_ROOT/cache/media-vault/$(git rev-parse HEAD)/media-vault"
  "$planner" --help

  scratch=$(mktemp -d "$ZEO_ROOT/tmp/media-vault-demo.XXXXXXXX")
  mkdir "$scratch/ingest" "$scratch/archive"
  printf 'demo-ingest\n' > "$scratch/ingest/.media-vault-root"
  printf 'demo-archive\n' > "$scratch/archive/.media-vault-root"
  printf 'synthetic clip\n' > "$scratch/ingest/clip.mov"

  "$planner" plan \
    --ingest "$scratch/ingest" --ingest-id demo-ingest \
    --ingest-device "$(stat -f '%d' "$scratch/ingest")" \
    --archive "$scratch/archive" --archive-id demo-archive \
    --archive-device "$(stat -f '%d' "$scratch/archive")" \
    > "$scratch/plan.json"
  printf 'Plan saved at %s/plan.json\n' "$scratch"
)
```

A successful result contains `plan_sha256`, sets `plan.complete` to `true`,
and includes one entry in `plan.rows` with `"action": "copy"`. The action
describes a proposed copy. The example stores the plan alongside the two
demo directories and leaves the archive directory with only its root marker.
Delete the printed `media-vault-demo.*` directory when you have finished.

For root admission, conflict handling and exit behavior, see the
[planner guide](docs/GO-PLAN.md). The demo admits only the scratch directories.
Runtime must admit the canonical paths, logical marker IDs and current device
numbers for any approved real-storage run. Legacy migration and catalog Make
targets are disabled.
