#!/bin/sh
# cc-rs msvc-style archiver shim for the check-only cross-probe (see README.md):
# creates an EMPTY archive at -out:PATH so the build script "succeeds" without
# producing anything linkable.
out=""
for a in "$@"; do
    case "$a" in
        -out:*) out="${a#-out:}" ;;
        /OUT:*) out="${a#/OUT:}" ;;
    esac
done
[ -n "$out" ] && : > "$out"
exit 0
