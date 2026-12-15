#!/usr/bin/env python3
"""Self-test for scripts/feature_test_coverage.py's CI-command parsing.

The coverage audit only credits a feature-gated test site to a CI leg it can
PARSE out of the workflow. A leg it silently fails to parse drops out of the
audit: that is how the Linux full-suite leg (wrapped in `xvfb-run`, piped into
`tee`) and the macOS test-target selector went uncounted. Pin the shapes CI
actually uses.
"""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import feature_test_coverage as f  # noqa: E402

FAILURES = []


def check(label, got, want):
    if got != want:
        FAILURES.append(f"{label}: got {got!r}, want {want!r}")


# A plain cargo leg passes through unchanged.
check("plain", f.expand_command("cargo nextest run -p openapp-style --features hot-reload"),
      [["cargo", "nextest", "run", "-p", "openapp-style", "--features", "hot-reload"]])
# The Linux full suite: Xvfb wrapper + stderr redirect + tee.
check("xvfb + tee", f.expand_command(
    'xvfb-run -a -s "-screen 0 1280x800x24" cargo nextest run --workspace -P ci-linux '
    "--no-fail-fast 2>&1 | tee nextest-linux.log"),
    [["cargo", "nextest", "run", "--workspace", "-P", "ci-linux", "--no-fail-fast"]])
# The Windows suite: PowerShell's Tee-Object after a pipe.
check("Tee-Object", f.expand_command(
    "cargo nextest run --workspace -P ci-windows 2>&1 | Tee-Object -FilePath nextest.log"),
    [["cargo", "nextest", "run", "--workspace", "-P", "ci-windows"]])
# Shell substitutions stay unparsed (their argv is not knowable statically).
check("substitution", f.expand_command("cargo nextest run -p $(pick)"), [])
check("Windows-resolved DevTools argv",
      f.expand_command("python3 scripts/devtools_gate.py"),
      [["cargo", "nextest", "run", "-p", "openapp-devtools",
        "--features", "devtools,widget-body", "--no-fail-fast", "--retries", "0",
        "--ignore-default-filter", "-E", "not binary(native_lifecycle)",
        "--message-format", "libtest-json-plus"]])

# The macOS test job's selector expands to one `cargo nextest run -p P ...`
# per selected package, with its passthrough flags.
legs = f.expand_command("python3 scripts/macos_test_targets.py --run --no-fail-fast")
if not legs:
    FAILURES.append("macos selector: expanded to no commands")
for argv in legs:
    if argv[:5] != ["cargo", "nextest", "run", "-p", argv[4]] or argv[-1] != "--no-fail-fast":
        FAILURES.append(f"macos selector: malformed leg {argv!r}")
check("macos --list is not a leg", f.expand_command("python3 scripts/macos_test_targets.py --list"), [])

if FAILURES:
    print("feature_test_coverage self-test FAILED:")
    for line in FAILURES:
        print("  " + line)
    sys.exit(1)
print(f"feature_test_coverage self-test: OK ({len(legs)} macOS selector legs)")
