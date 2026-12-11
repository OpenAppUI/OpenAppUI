"""Resolve executable names before spawning, including Windows PATHEXT wrappers."""
import os
import shutil


def resolve(argv):
    # CreateProcess does not search PATHEXT like a shell does. An explicit
    # .cmd path works, and keeps arguments separate (no shell=True/string join).
    command = os.environ.get("CARGO", "cargo") if argv[0] == "cargo" else argv[0]
    return [shutil.which(command) or command, *argv[1:]]
