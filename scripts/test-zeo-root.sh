#!/bin/bash
# Offline checks for zeo-root.sh. Usage: test-zeo-root.sh <empty scratch directory>
set -euo pipefail
helper="$(cd -- "$(dirname -- "$0")" && pwd -P)/zeo-root.sh"
base=$(cd -P -- "$1" && pwd -P)
mkdir "$base/root" "$base/outside" "$base/locked" "$base/escape"
ln -s "$base/root" "$base/link"
ln -s "$base/outside" "$base/escape/cache"
chmod 500 "$base/locked"

resolve() { # resolve <ZEO_ROOT value> <relative directory>
    ZEO_ROOT=$1 bash -c 'set -euo pipefail; source "$1"; zeo_dir "$2"' _ "$helper" "$2"
}
refuses() { # refuses <label> <ZEO_ROOT value>
    if resolve "$2" cache/go-build >/dev/null 2>&1; then
        printf 'FAIL: accepted %s\n' "$1" >&2
        exit 1
    fi
}

refuses 'a missing value' ''
refuses 'a relative path' root
refuses 'the filesystem root' /
refuses 'an absent directory' "$base/absent"
refuses 'a symlinked root' "$base/link"
refuses 'a trailing slash' "$base/root/"
refuses 'an unwritable root' "$base/locked"
refuses 'a symlinked subdirectory' "$base/escape"
[[ -z $(ls -A "$base/outside") ]] || { echo 'FAIL: wrote through a symlink' >&2; exit 1; }
[[ $(resolve "$base/root" cache/go-build) == "$base/root/cache/go-build" ]]
[[ -d $base/root/cache/go-build ]]
wrapper="$(dirname -- "$helper")/with-zeo-env.sh"
for name in TMPDIR UV_CACHE_DIR UV_PYTHON_INSTALL_DIR UV_PYTHON_BIN_DIR; do
    value=$(ZEO_ROOT="$base/root" bash "$wrapper" printenv "$name")
    [[ $value == "$base/root/"* && -d $value ]] ||
        { printf 'FAIL: %s is outside ZEO_ROOT\n' "$name" >&2; exit 1; }
done
if ZEO_ROOT= bash "$wrapper" true >/dev/null 2>&1; then
    echo 'FAIL: wrapper ran without ZEO_ROOT' >&2
    exit 1
fi
chmod 700 "$base/locked"
echo 'ZEO_ROOT checks passed.'
