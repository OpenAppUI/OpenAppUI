#!/usr/bin/env python3
"""Run shared compositor qualification on an unlocked native Windows desktop."""
import argparse
import json
import os
from pathlib import Path
import platform
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path)
    parser.add_argument('--performance', action='store_true', help='release matrix, validation disabled')
    parser.add_argument('--no-build', action='store_true', help='use already-built examples')
    args = parser.parse_args()
    assert sys.platform == 'win32', 'native Windows required'
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    env = os.environ.copy()
    env['CARGO_INCREMENTAL'] = '0'
    for key in ('OPENAPP_DUMP_FRAME', 'OPENAPP_TRACE_STDERR', 'VK_DRIVER_FILES', 'VK_ICD_FILENAMES',
                'VK_INSTANCE_LAYERS', 'VK_LAYER_VALIDATE_SYNC'):
        env.pop(key, None)
    if not args.performance:
        env['VK_INSTANCE_LAYERS'] = 'VK_LAYER_KHRONOS_validation'
        env['VK_LAYER_VALIDATE_SYNC'] = '1'
    profile = 'release' if args.performance else 'debug'
    target = Path(env.get('CARGO_TARGET_DIR', ROOT / 'target')).resolve() / profile / 'examples'
    manifest = {'platform': platform.platform(), 'profile': profile,
                'validation': not args.performance, 'runs': []}

    def run(name, command, timeout=240):
        entry = {'name': name, 'command': list(map(str, command))}
        manifest['runs'].append(entry)
        try:
            log_path = output / f'{name}.log'
            with log_path.open('w', encoding='utf-8') as log:
                result = subprocess.run(command, cwd=ROOT, env=env, stdout=log,
                                        stderr=subprocess.STDOUT, timeout=timeout)
            entry['exit_code'] = result.returncode
            assert result.returncode == 0, f'{name} failed: {log_path}'
            log_text = log_path.read_text(encoding='utf-8', errors='replace')
            assert not any(marker in log_text for marker in ('ERROR ', 'VUID-', 'Validation Error')), log_path
        finally:
            (output / 'run.json').write_text(json.dumps(manifest, indent=2), encoding='utf-8')

    examples = ['wgpu_vulkan_matrix']
    if not args.performance:
        examples += ['wgpu_vulkan_session', 'resource_churn']
    if not args.no_build:
        command = ['cargo', 'build', '--locked', '-p', 'openapp-paint', '--features', '__vulkan-test-support']
        if args.performance:
            command += ['--release']
        for example in examples:
            command += ['--example', example]
        run('build', command, timeout=1800)
    run('matrix', [target / 'wgpu_vulkan_matrix.exe', output / 'matrix'])
    run('matrix-no-timestamps', [target / 'wgpu_vulkan_matrix.exe', output / 'matrix-no-timestamps', '--no-gpu-timing'])
    if not args.performance:
        run('session', [target / 'wgpu_vulkan_session.exe'])
        run('churn', [target / 'resource_churn.exe'])
    run('evidence-gate', [sys.executable, ROOT / 'scripts/compositor/check_metal_matrix.py', output / 'matrix'])
    print(f'PASS Windows matrix: {output}; host performance budgets require separate review')


if __name__ == '__main__':
    main()
