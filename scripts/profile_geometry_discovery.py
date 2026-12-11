#!/usr/bin/env python3
"""Profile already-built geometry tests selected by a cargo-nextest JSON listing.

Generate the listing with the same Cargo settings as the validated workspace:
  cargo nextest list --workspace --message-format json > /tmp/geometry-tests.json
Then run this script with --listing and --output. Timing, work and allocation
passes run serially in separate processes. No Cargo build occurs during profiling.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import time


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--listing', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--samples', type=int, default=200)
    parser.add_argument('--repetitions', type=int, default=3)
    args = parser.parse_args()
    if not 8 <= args.samples <= 1000 or args.repetitions < 1:
        parser.error('samples must be 8..1000 and repetitions must be positive')
    root = Path(__file__).resolve().parent.parent
    runner = root / 'scripts/test_runner.sh'
    listing = json.loads(args.listing.read_text())
    prefix = 'runtime::geometry_efficiency_tests::discovery::'
    tests = {
        'stages': prefix + 'discovery_stage_timing_matrix',
        'pending': prefix + 'pending_drop_timing_profile',
        'dispatch': 'geometry_discovery_reference_dispatch_profile',
        'work': prefix + 'discovery_work_matrix',
        'allocations': 'geometry_discovery_cold_binding_and_pending_removal_allocations',
    }
    binaries = {}
    for label, test in tests.items():
        matches = [suite for suite in listing['rust-suites'].values()
                   if test in suite['testcases']]
        if len(matches) != 1:
            raise RuntimeError(f'{label}: expected one compiled suite, got {len(matches)}')
        binary = Path(matches[0]['binary-path'])
        binaries[label] = {'path': str(binary), 'sha256': digest(binary), 'test': test}
    args.output.mkdir(parents=True, exist_ok=True)
    manifest = {
        'source_head': subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=root, text=True).strip(),
        'source_status': subprocess.check_output(['git', 'status', '--short'], cwd=root, text=True),
        'rustc': subprocess.check_output(['rustc', '--version'], text=True).strip(),
        'started_utc': time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime()),
        'samples': args.samples, 'repetitions': args.repetitions, 'binaries': binaries,
    }
    (args.output / 'manifest.json').write_text(json.dumps(manifest, indent=2) + '\n')
    env = dict(os.environ, OPENAPP_DISCOVERY_SAMPLES=str(args.samples),
               OPENAPP_STRESS_DIVISOR='1', PROPTEST_CASES='256')

    def run(label, suffix, all_tests=False):
        info = binaries[label]
        binary = Path(info['path'])
        if digest(binary) != info['sha256']:
            raise RuntimeError(f'{label}: compiled binary changed')
        command = [str(runner), str(binary), '--nocapture', '--test-threads=1']
        if not all_tests:
            command += ['--exact', info['test']]
        log = args.output / f'{label}-{suffix}.log'
        with log.open('w') as out:
            result = subprocess.run(command, cwd=root, env=env, stdout=out, stderr=subprocess.STDOUT)
        print(f'{log.name}: exit {result.returncode}', flush=True)
        if result.returncode:
            raise SystemExit(result.returncode)

    for repetition in range(1, args.repetitions + 1):
        for label in ['stages', 'pending', 'dispatch']:
            run(label, f'r{repetition}')
    run('work', 'final')
    run('allocations', 'final', all_tests=True)


if __name__ == '__main__':
    main()
