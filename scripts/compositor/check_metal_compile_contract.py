#!/usr/bin/env python3
"""Prove the pinned Metal timeout red, then test the actual replacement archive."""
import argparse
import hashlib
import json
from pathlib import Path
import platform
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--skia-out', type=Path, help='out directory from skia-bindings build-script-executed')
    args = parser.parse_args()
    if platform.system() != 'Darwin':
        parser.error('this Objective-C/Metal contract requires macOS')
    out = args.skia_out
    if out is None:
        result = subprocess.run(['cargo', 'build', '--offline', '-p', 'openapp-paint',
                                 '--features', 'wgpu-compositor', '--message-format=json'],
                                cwd=ROOT, text=True, stdout=subprocess.PIPE, check=True)
        for line in result.stdout.splitlines():
            message = json.loads(line)
            if message.get('reason') == 'build-script-executed' and 'skia-bindings' in message.get('package_id', ''):
                out = Path(message['out_dir'])
    assert out is not None, 'missing selected Skia build output'
    extension = out / 'openapp-paragraph-extension'
    receipt = json.loads((extension / 'qualification-inputs.json').read_text())
    patched = extension / 'libskmetal_openapp.a'
    assert hashlib.sha256(patched.read_bytes()).hexdigest() == receipt['metal_archive_sha256']
    assert receipt['native_before'] == receipt['native_after'], 'cached core was modified'
    fixture = ROOT / 'third_party/rust_skia_openapp/skia-bindings/tests/metal_compile_contract.mm'
    frameworks = [item for name in ('Foundation', 'Metal', 'CoreGraphics', 'CoreText', 'QuartzCore', 'IOKit', 'ApplicationServices')
                  for item in ('-framework', name)]
    with tempfile.TemporaryDirectory(prefix='openapp-metal-contract-') as temporary:
        temporary = Path(temporary)
        for label, archives in [('original', []), ('fixed', [str(patched)])]:
            executable = temporary / label
            subprocess.run(['clang++', '-std=c++20', '-fobjc-arc', '-mmacosx-version-min=14.0',
                            str(fixture), *archives, str(out / 'skia/libskia.a'),
                            *frameworks, '-o', str(executable)], check=True)
            result = subprocess.run([str(executable)], text=True, stdout=subprocess.PIPE,
                                    stderr=subprocess.STDOUT, timeout=20)
            print(result.stdout, end='')
            if label == 'original':
                assert result.returncode == 42, 'original must fail specifically for discarded valid results'
                assert 'valid delayed library discarded' in result.stdout
                assert 'valid delayed pipeline discarded' in result.stdout
            else:
                assert result.returncode == 0, 'qualified production replacement failed'
        print('PASS original RED / qualified replacement GREEN; cache archive receipts unchanged')


if __name__ == '__main__':
    main()
