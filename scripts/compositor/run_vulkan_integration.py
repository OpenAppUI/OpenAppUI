#!/usr/bin/env python3
"""Serial Windows integration checks on an unlocked desktop; preserve every log."""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
FAULT_TEST = (
    r"test __private::compositor::executor::scene_gpu::fault_tests::"
    r"(?:a_faulted_session_is_never_shared_again|"
    r"an_uncaptured_wgpu_error_faults_the_session_instead_of_aborting_the_process)"
)
FAULT_DIAGNOSTIC = (
    r"ERROR openapp_paint::__private::compositor::executor: "
    r"wgpu compositor error: Validation Error\n\n"
    r"Caused by:\n  In Device::create_texture, label = 'deliberately invalid'\n"
    r"    Dimension X is zero\n; the session is retired and rebuilt"
)
EXPECTED_FAULT = re.compile(
    rf"^(?:{FAULT_TEST} \.\.\. {FAULT_DIAGNOSTIC}\nok"
    rf"|{FAULT_DIAGNOSTIC}\n{FAULT_TEST} \.\.\. ok)$",
    re.MULTILINE,
)


def verdict(code, output, gpu):
    if code:
        return code
    # These two named fault tests deliberately create an invalid texture.
    # Require the entire expected diagnostic and successful test marker.
    diagnostics = EXPECTED_FAULT.sub("", output)
    if any(marker in diagnostics for marker in ('ERROR ', 'VUID-', 'Validation Error')):
        return 1
    if gpu and 'VK_LAYER_KHRONOS_validation' not in output:
        return 1
    return 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    assert sys.platform == 'win32', 'native Windows required'
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    env = os.environ.copy()
    env.update(VK_INSTANCE_LAYERS='VK_LAYER_KHRONOS_validation',
               VK_LAYER_VALIDATE_SYNC='1', CARGO_INCREMENTAL='0')
    for key in ('VK_DRIVER_FILES', 'VK_ICD_FILENAMES', 'OPENAPP_DUMP_FRAME'):
        env.pop(key, None)
    records = []

    def run(name, command, gpu=True, dump=False):
        current = env.copy()
        if dump:
            current['OPENAPP_DUMP_FRAME'] = str(output / f'{name}.png')
        with (output / f'{name}.log').open('w', encoding='utf-8') as log:
            result = subprocess.run(command, cwd=ROOT, env=current, stdout=log,
                                    stderr=subprocess.STDOUT, timeout=1800)
        transcript = (output / f'{name}.log').read_text(encoding='utf-8', errors='replace')
        status = verdict(result.returncode, transcript, gpu)
        records.append(dict(name=name, command=command, exit_code=result.returncode,
                            validation_gate=status))
        (output / 'run.json').write_text(json.dumps(records, indent=2), encoding='utf-8')
        assert status == 0, f'{name} failed; see {output / (name + ".log")}'
        if dump:
            assert (output / f'{name}.png').is_file(), 'missing counter pixel witness'
        print(f'PASS {name}', flush=True)

    run('contracts', ['cargo', 'test', '--locked', '-p', 'openapp-paint', '--lib',
                     '--features', '__vulkan-test-support', 'compositor::', '--',
                     '--test-threads=1', '--nocapture'])
    widget = ['cargo', 'test', '--locked', '-p', 'openapp-widgets', '--features',
              '__vulkan-test-support']
    run('viewport', widget + ['--test', 'compositor_viewport_vulkan', '--', '--test-threads=1'], gpu=False)
    run('overlays', widget + ['--test', 'retained_overlays_vulkan'])
    platform = ['cargo', 'run', '--locked', '-p', 'openapp-platform', '--features',
                'gpu-vulkan,__test-support,openapp-paint/__vulkan-test-support', '--example']
    run('scheduling', platform + ['wgpu_native_scheduling_probe'])
    run('loss-fallback', platform + ['wgpu_vulkan_loss_fallback'])
    counter = ['cargo', 'test', '--locked', '-p', 'counter', '--test', 'wgpu_native',
               '--features', 'wgpu-native-test']
    run('counter-gpu', counter, dump=True)
    run('counter-software', counter + ['--', '--softbuffer'], gpu=False, dump=True)


if __name__ == '__main__':
    main()
