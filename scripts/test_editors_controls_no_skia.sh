#!/usr/bin/env bash
# Compatibility entry point; configuration lives in the Python runner.
set -euo pipefail
script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
exec python3 "$script_dir/test_editors_controls_no_skia.py" "$@"
