#!/bin/bash
# Build the planner once per commit under ZEO_ROOT/cache. The result is unsigned
# and is not a release: signed binaries are the only ones that belong in bin/.
set -euo pipefail
cd -- "$(dirname -- "$0")/.."
if [[ "$(uname -s):$(uname -m)" != Darwin:arm64 ]]; then
    printf 'The planner build requires a Darwin ARM64 host.\n' >&2
    exit 1
fi
source scripts/zeo-root.sh
changes=$(git status --porcelain)
if [[ -n $changes ]]; then
    printf 'Commit or remove local changes first; a build is named after its commit.\n' >&2
    exit 1
fi
commit=$(git rev-parse HEAD)
output=$(zeo_dir "cache/media-vault/$commit")
if [[ -f $output/media-vault ]] &&
    (cd "$output" && shasum -a 256 -c --status media-vault.sha256) 2>/dev/null; then
    printf 'Reused build: %s/media-vault\n' "$output"
    exit 0
fi
TMPDIR=$(zeo_dir tmp)
GOCACHE=$(zeo_dir cache/go-build)
GOMODCACHE=$(zeo_dir cache/go-mod)
export TMPDIR GOCACHE GOMODCACHE GOTMPDIR="$TMPDIR"
export CGO_ENABLED=0 GOTOOLCHAIN=local GOWORK=off
scratch=$(mktemp -d "$TMPDIR/media-vault-build.XXXXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
go build -mod=readonly -trimpath -buildvcs=true -o "$scratch/media-vault" ./cmd/media-vault
(cd "$scratch" && shasum -a 256 media-vault > media-vault.sha256)
mv -f "$scratch/media-vault" "$scratch/media-vault.sha256" "$output/"
printf 'Built: %s/media-vault\n' "$output"
