#!/bin/bash
# Run a command with scratch files and uv state under ZEO_ROOT.
set -euo pipefail
source "$(dirname -- "$0")/zeo-root.sh"
TMPDIR=$(zeo_dir tmp)
UV_CACHE_DIR=$(zeo_dir cache/uv)
UV_PYTHON_INSTALL_DIR=$(zeo_dir cache/uv-python)
UV_PYTHON_BIN_DIR=$(zeo_dir cache/uv-bin)
export TMPDIR UV_CACHE_DIR UV_PYTHON_INSTALL_DIR UV_PYTHON_BIN_DIR
exec "$@"
