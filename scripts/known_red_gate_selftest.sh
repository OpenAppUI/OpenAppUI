#!/usr/bin/env bash
# Was: a second registry/parser self-test maintained in shell.
set -eu
exec python3 "$(dirname "$0")/test_known_red.py" "$@"
