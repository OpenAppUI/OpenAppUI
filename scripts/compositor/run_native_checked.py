#!/usr/bin/env python3
"""Run native acceptance without accepting logged GPU failures as a clean pass."""
import argparse
import re
import subprocess
import sys

ERRORS = re.compile(
    r'Shader compilation error|Error Domain=org\.skia\.ganesh|'
    r'validation (?:error|failed)|Execution of the command buffer was aborted|'
    r'validate\w*:\d+: failed assertion', re.IGNORECASE)


def verdict(returncode, output):
    if returncode:
        return returncode
    if ERRORS.search(output):
        return 1
    if not all(marker in output for marker in (
        'Metal API Validation Enabled', 'Metal GPU Validation Enabled')):
        return 1
    return 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('command', nargs=argparse.REMAINDER)
    command = parser.parse_args().command
    if command[:1] == ['--']:
        command = command[1:]
    if not command:
        parser.error('provide a command after --')
    output = []
    with subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                          text=True, errors='replace', bufsize=1) as process:
        for line in process.stdout:
            print(line, end='', flush=True)
            output.append(line)
        returncode = process.wait()
    result = verdict(returncode, ''.join(output))
    if result and not returncode:
        print('FAIL native diagnostics: GPU error or missing validation enablement; exit 0 is insufficient.', file=sys.stderr)
    return result


if __name__ == '__main__':
    raise SystemExit(main())
