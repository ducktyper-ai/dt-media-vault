#!/bin/bash
set -euo pipefail
cd -- "$(dirname -- "$0")/.."
package=false
if [[ $# == 1 && $1 == --package ]]; then
    package=true
elif [[ $# != 0 ]]; then
    printf 'Usage: %s [--package]\n' "$0" >&2
    exit 2
fi
if [[ "$(uname -s):$(uname -m)" != Darwin:arm64 ]]; then
    printf 'The Go binary gate requires the admitted native Darwin ARM64 host.\n' >&2
    exit 1
fi
source scripts/zeo-root.sh
TMPDIR=$(zeo_dir tmp)
GOCACHE=$(zeo_dir cache/go-build)
GOMODCACHE=$(zeo_dir cache/go-mod)
jobs=$(zeo_dir jobs)
export TMPDIR GOCACHE GOMODCACHE GOTMPDIR="$TMPDIR"
scratch=$(mktemp -d "$jobs/media-vault-verify.XXXXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
mkdir "$scratch/root-checks"
bash scripts/test-zeo-root.sh "$scratch/root-checks"
export CGO_ENABLED=0 GOTOOLCHAIN=local GOWORK=off
go version
go test -mod=readonly ./...
go build -mod=readonly -trimpath -o "$scratch/media-vault" ./cmd/media-vault
file "$scratch/media-vault" | grep -Eq 'Mach-O 64-bit executable arm64'
otool -L "$scratch/media-vault" | tee "$scratch/imports"
awk '
    NR == 1 { next }
    $1 == "/usr/lib/libSystem.B.dylib" || $1 == "/usr/lib/libSystem.dylib" { next }
    $1 == "/usr/lib/libresolv.9.dylib" { next }
    $1 ~ /^\/System\/Library\/Frameworks\// && $1 !~ /\/\.\.?(\/|$)|\/\// { next }
    { print "Unexpected Mach-O import: " $1 > "/dev/stderr"; failed = 1 }
    END { exit failed || NR < 2 }
' "$scratch/imports"
"$scratch/media-vault" --help
shasum -a 256 "$scratch/media-vault"

if [[ "$package" == true ]]; then
    # Copy the exact verified executable. A failed run never prints a candidate path.
    name=media-vault-darwin-arm64.tar.gz
    mkdir "$scratch/package"
    cp LICENSE "$scratch/package/LICENSE"
    cp "$scratch/media-vault" "$scratch/package/media-vault"
    COPYFILE_DISABLE=1 tar -czf "$scratch/$name" -C "$scratch/package" LICENSE media-vault
    (cd "$scratch" && shasum -a 256 "$name" > "$name.sha256")
    output=$(mktemp -d "$jobs/media-vault-candidate.XXXXXXXX")
    mv "$scratch/$name" "$scratch/$name.sha256" "$output/"
    printf 'Release candidate: %s/%s\n' "$output" "$name"
fi
