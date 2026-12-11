#!/usr/bin/env python3
"""Run the Metal-only P6 matrix on an unlocked native desktop."""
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
    parser.add_argument('--performance', action='store_true', help='release build, Metal validation disabled')
    parser.add_argument('--move-display', action='store_true')
    parser.add_argument('--budget', type=Path)
    args = parser.parse_args()
    assert sys.platform == 'darwin', 'P6 native matrix requires macOS; emulation does not qualify'
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    env = os.environ.copy()
    env['CARGO_INCREMENTAL'] = '0'
    for name in ('OPENAPP_DUMP_FRAME', 'OPENAPP_RENDERER'):
        env.pop(name, None)
    for name in ('MTL_DEBUG_LAYER', 'MTL_SHADER_VALIDATION'):
        if args.performance:
            env.pop(name, None)
        else:
            env[name] = '1'
    manifest = {'platform': platform.platform(), 'validation': not args.performance,
                'profile': 'release' if args.performance else 'dev', 'runs': []}
    displays = json.loads(subprocess.check_output(['system_profiler', 'SPDisplaysDataType', '-json'], text=True))
    def scrub(value):
        if isinstance(value, dict):
            return {key: scrub(item) for key, item in value.items() if 'serial' not in key.lower()}
        if isinstance(value, list):
            return [scrub(item) for item in value]
        return value
    (output / 'displays.json').write_text(json.dumps(scrub(displays), indent=2) + '\n')
    (output / 'os.txt').write_text(subprocess.check_output(['sw_vers'], text=True))
    power = subprocess.check_output(['pmset', '-g', 'batt'], text=True).splitlines()[0]
    (output / 'power.txt').write_text(power + '\n')
    def run(name, command, timeout=300):
        entry = {'name': name, 'command': command}
        manifest['runs'].append(entry)
        try:
            with (output / f'{name}.log').open('w') as log:
                result = subprocess.run(command, cwd=ROOT, env=env, stdout=log, stderr=subprocess.STDOUT, timeout=timeout)
            entry['exit_code'] = result.returncode
            assert result.returncode == 0, f'{name} failed; see {output / (name + ".log")}'
        finally:
            (output / 'run.json').write_text(json.dumps(manifest, indent=2) + '\n')
    def example(package, name, features, arguments=()):
        command = ['cargo', 'run', '--offline']
        if args.performance:
            command.append('--release')
        return command + ['-p', package, '--example', name, '--features', features, '--', *arguments]
    features = '__compositor-test-support'
    run('matrix', example('openapp-paint', 'wgpu_metal_matrix', features,
        [str(output / 'matrix')] + (['--move-display'] if args.move_display else [])))
    # A second pass quantifies diagnostic overhead; it is not substituted for
    # the timestamped run's GPU distribution.
    run('matrix-no-timestamps', example('openapp-paint', 'wgpu_metal_matrix', features,
        [str(output / 'matrix-no-timestamps'), '--no-gpu-timing']))
    run('lifecycle', example('openapp-paint', 'wgpu_metal_scene', features))
    run('multi-window', example('openapp-paint', 'wgpu_metal_session', features))
    run('widgets', example('openapp-widgets', 'compositor_viewports', 'wgpu-compositor,__test-support', ['--smoke']))
    check = [sys.executable, str(ROOT / 'scripts/compositor/check_metal_matrix.py'), str(output / 'matrix')]
    if args.move_display:
        check.append('--require-display-move')
    if args.budget:
        check += ['--budget', str(args.budget.resolve())]
    run('evidence-gate', check)
    print(f'Completed native runs: {output}. Inspect logs and review timing budgets before P7.')


if __name__ == '__main__':
    main()
