#!/usr/bin/env python3
"""Extract geometry discovery probe lines from saved nextest logs.

Pass only final successful run logs. This parser does not run tests, infer a pass,
combine inclusive timings, or treat requested allocation bytes as retained memory.
Example: python3 scripts/collect_geometry_discovery.py --json /tmp/data.json --csv /tmp/data.csv /tmp/discovery-*.log
"""
import argparse
import csv
import json
import re
from pathlib import Path


def value(text):
    if text in ("true", "false"):
        return text == "true"
    if re.fullmatch(r"\d+", text):
        return int(text)
    return text


def collect(paths):
    records = []
    for path in paths:
        for line in path.read_text().splitlines():
            match = re.search(r"\b(DISCOVERY_[A-Z_]+) (.*)", line)
            if not match:
                continue
            kind, body = match.groups()
            row = {"run": path.name, "kind": kind}
            row.update((key, value(val)) for key, val in re.findall(r"(\w+)=([^\s]+)", body))
            row.update((key, int(val)) for key, val in re.findall(r"(\w+):\s*(\d+)", body))
            records.append(row)
    return records


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("logs", nargs="+", type=Path)
    parser.add_argument("--json", type=Path)
    parser.add_argument("--csv", type=Path)
    args = parser.parse_args()
    records = collect(args.logs)
    if not records:
        parser.error("no DISCOVERY_ observations found")
    if args.json:
        args.json.write_text(json.dumps({"schema_version": 1, "records": records}, indent=2) + "\n")
    if args.csv:
        columns = ["run", "kind"] + sorted(set().union(*(row.keys() for row in records)) - {"run", "kind"})
        with args.csv.open("w", newline="") as stream:
            writer = csv.DictWriter(stream, fieldnames=columns)
            writer.writeheader()
            writer.writerows(records)
    counts = {kind: sum(row["kind"] == kind for row in records) for kind in sorted({row["kind"] for row in records})}
    print(json.dumps({"records": len(records), "kinds": counts}))


if __name__ == "__main__":
    main()
