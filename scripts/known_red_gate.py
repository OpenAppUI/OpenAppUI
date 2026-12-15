#!/usr/bin/env python3
"""Adjudicate nextest's own exit status against the common known-red registry.

Both complete human transcripts and strict JSONL reports use known_red.judge.
Malformed, truncated, inconsistent and build/runner failures fail closed.
"""
import argparse
import sys
from known_red import REGISTRY, registry, read_jsonl, read_transcript, judge, host_sections

DEFAULT_REGISTRY = str(REGISTRY)
def load_registry(path, sections=("default",)):
    # Was: a second text registry parser.
    return list(registry(path, sections))
def parse_transcript(path):
    report = read_transcript(path)
    return set(report.failed), len(report.failed), True
def parse_jsonl(path):
    # Was: malformed/non-JSON records were silently skipped.
    report = read_jsonl(path)
    return set(report.failed), len(report.failed), True

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exit-code", type=int, required=True)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--transcript")
    source.add_argument("--jsonl")
    parser.add_argument("--roster", help="frozen pre-run nextest identity/ignored listing (JSONL only)")
    parser.add_argument("--registry", action="append")
    parser.add_argument("--section", action="append", choices=("default", "linux", "devtools"))
    parser.add_argument("--host-sections", action="store_true", help="select the existing platform sections for this host")
    parser.add_argument("--label", default="known-red gate")
    parser.add_argument("--full-run", action="store_true")
    args = parser.parse_args()
    if args.roster and not args.jsonl:
        parser.error("--roster requires --jsonl")
    try:
        allowed = {}
        for path in args.registry or [REGISTRY]:
            for key, row in registry(path, args.section or (host_sections() if args.host_sections else ("default",))).items():
                if key in allowed:
                    raise ValueError(f"duplicate selected registry entry: {key}")
                allowed[key] = row
        report = read_transcript(args.transcript) if args.transcript else read_jsonl(args.jsonl, args.roster)
        now_green = judge(report, args.exit_code, allowed,
                          require_all=args.full_run and report.complete_identities)
        for key in sorted(report.failed):
            print(f"[{args.label}] KNOWN RED {key}")
        if args.full_run:
            for key in now_green:
                print(f"[{args.label}] NOW GREEN: remove reviewed registry entry: {key}")
        print(f"[{args.label}] PASS: {report.total} tests reported, {len(report.failed)} documented reds")
        return 0
    except (OSError, ValueError, KeyError, TypeError) as error:
        print(f"[{args.label}] FAIL: {error}", file=sys.stderr)
        return 1

if __name__ == "__main__":
    sys.exit(main())
