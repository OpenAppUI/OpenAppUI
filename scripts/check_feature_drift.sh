#!/usr/bin/env bash
# Shim (Windows-port Wave 0, dev-04): the gate lives in scripts/check_feature_drift.py so it
# runs identically on every OS. Usage: scripts/check_feature_drift.sh [--target <triple>]
exec python3 "$(dirname "$0")/check_feature_drift.py" "$@"
