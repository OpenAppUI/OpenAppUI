#!/usr/bin/env python3
"""Export the caller's nonempty Cargo target, or the workspace target, for CI."""
import os
from pathlib import Path


def export_target(environment):
    target = environment.get("CARGO_TARGET_DIR") or str(Path(environment["GITHUB_WORKSPACE"]) / "target")
    with Path(environment["GITHUB_ENV"]).open("a", encoding="utf-8", newline="\n") as output:
        output.write("CARGO_TARGET_DIR=" + target + "\n")


if __name__ == "__main__":
    export_target(os.environ)
