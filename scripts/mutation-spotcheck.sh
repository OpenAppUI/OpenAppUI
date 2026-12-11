#!/usr/bin/env bash
# Was: copied line-pinned loops treated compiler failures as caught and reset dirty files.
set -euo pipefail
exec python3 "$(dirname "$0")/mutation_spotcheck.py" --family text "$@"
