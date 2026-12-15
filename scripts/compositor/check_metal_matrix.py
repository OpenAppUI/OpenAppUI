#!/usr/bin/env python3
"""Validate native matrix evidence; a missing hardware run is never a pass."""
import argparse
import csv
import json
import math
import re
import struct
import zlib
from pathlib import Path

MODES = ('idle-expose', 'viewport-only', 'dirty-ui', 'glass-viewport')


def rows(path):
    with path.open() as source:
        values = list(csv.DictReader(source))
    assert len(values) == 4 and {v['mode'] for v in values} == set(MODES), f'{path}: incomplete modes'
    return {v['mode']: v for v in values}


def samples(path):
    """Validate actual measured frames, not just a claimed summary count."""
    groups = {mode: {} for mode in MODES}
    seen = set()
    with path.open() as source:
        for row in csv.DictReader(source):
            mode, frame = row['mode'], int(row['frame'])
            assert mode in groups and frame > 0, f'{path}: invalid sample identity'
            assert frame not in seen, f'{path}: duplicate frame {frame}'
            seen.add(frame)
            value = float(row['microseconds'])
            assert math.isfinite(value) and value > 0, f'{path}: invalid raw timing'
            groups[mode][frame] = value
    assert all(len(values) == 300 for values in groups.values()), f'{path}: incomplete raw samples'
    return groups


def validate_png(path):
    """Validate the harness's complete non-interlaced RGBA8 capture.

    The native harness owns analytic pixel assertions. Here we verify chunk CRCs,
    decompress all scanlines, and reject truncated pixels or invalid filters.
    This needs no optional imaging dependency on the evidence-checking host.
    """
    data = path.read_bytes()
    assert data[:8] == b'\x89PNG\r\n\x1a\n', f'{path}: missing screenshot'
    offset, header, compressed, ended = 8, None, bytearray(), False
    while offset < len(data):
        assert offset + 12 <= len(data), f'{path}: truncated PNG chunk'
        length = struct.unpack_from('>I', data, offset)[0]
        kind = data[offset + 4:offset + 8]
        end = offset + 8 + length
        assert end + 4 <= len(data), f'{path}: truncated PNG data'
        payload = data[offset + 8:end]
        assert zlib.crc32(kind + payload) == struct.unpack_from('>I', data, end)[0], f'{path}: PNG CRC mismatch'
        if header is None:
            assert kind == b'IHDR' and length == 13, f'{path}: missing PNG header'
            width, height, depth, color, compression, filtering, interlace = struct.unpack('>IIBBBBB', payload)
            assert 0 < width <= 16384 and 0 < height <= 16384, f'{path}: invalid PNG extent'
            assert (depth, color, compression, filtering, interlace) == (8, 6, 0, 0, 0), f'{path}: expected RGBA8 capture'
            header = (width, height)
        elif kind == b'IHDR':
            raise AssertionError(f'{path}: duplicate PNG header')
        elif kind == b'IDAT':
            compressed.extend(payload)
        elif kind == b'IEND':
            assert length == 0 and end + 4 == len(data), f'{path}: invalid PNG end'
            ended = True
        offset = end + 4
    assert header and ended and compressed, f'{path}: incomplete PNG'
    stride = width * 4 + 1
    expected = stride * height
    decoder = zlib.decompressobj()
    try:
        decoded = decoder.decompress(compressed, expected + 1)
    except zlib.error as error:
        raise AssertionError(f'{path}: invalid PNG compression') from error
    assert decoder.eof and not decoder.unused_data and len(decoded) == expected, f'{path}: incomplete PNG pixels'
    assert all(decoded[y * stride] <= 4 for y in range(height)), f'{path}: invalid PNG filter'
    return header


def validate(root, require_move=False):
    status = (root / 'status.txt').read_text()
    assert status.startswith(('PASS native Metal matrix\n', 'PASS native GPU matrix\n')), 'native matrix did not finish'
    assert 'timestamp_supported=true\n' in status, 'native GPU timestamp evidence is required'
    assert 'dropped_timestamps=0\n' in status, 'GPU samples were dropped'
    if require_move:
        assert 'display_move=executed;' in status, 'physical display move has not been verified'
    host = (root / 'host.txt').read_text()
    fingerprint = '\n'.join(line for line in host.splitlines() if line.startswith(('adapter=', 'initial_scale=', 'initial_extent=', 'configuration=', 'profile=', 'metal_api_validation=', 'metal_shader_validation=', 'vulkan_layers=', 'vulkan_sync_validation=', 'monitor=', 'checkpoint=')))
    assert fingerprint and 'initial_scale=' in fingerprint, 'missing host/extent metadata'
    cpu, gpu = rows(root / 'timings.csv'), rows(root / 'gpu-timings.csv')
    raw = {kind: samples(root / f'{kind}-samples.csv') for kind in ('cpu', 'gpu')}
    result = {}
    for mode in MODES:
        c, g = cpu[mode], gpu[mode]
        assert int(c['cpu_n']) == int(g['gpu_n']) == 300, f'{mode}: incomplete timing distribution'
        assert raw['cpu'][mode].keys() == raw['gpu'][mode].keys(), f'{mode}: CPU/GPU frame mismatch'
        for kind, values in [('cpu', c), ('gpu', g)]:
            timings = [float(values[f'{kind}_p{p}_us']) for p in (50, 95, 99)]
            assert all(math.isfinite(v) and v > 0 for v in timings), f'{mode}: invalid timings'
            assert timings == sorted(timings), f'{mode}: invalid percentile order'
            ordered = sorted(raw[kind][mode].values())
            for percentile, reported in zip((50, 95, 99), timings):
                actual = ordered[math.ceil(len(ordered) * percentile / 100) - 1]
                assert math.isclose(reported, actual, rel_tol=0, abs_tol=0.0011), f'{mode}: {kind} summary disagrees with raw samples'
        # Historical captures called this final-composition counter 'submissions'.
        submissions = c.get('composition_submissions', c.get('submissions'))
        assert int(submissions) == int(c['presents']) == 300, f'{mode}: composition submission mismatch'
        if mode != 'dirty-ui':
            assert all(int(c[key]) == 0 for key in ('recordings', 'rasters', 'ui_flushes')), f'{mode}: clean UI did work'
        if mode == 'idle-expose':
            assert int(c['compositions']) == int(c['composition_pixels']) == 0, 'idle composition regression'
        else:
            assert int(c['compositions']) == 300 and int(c['composition_pixels']) > 0, f'{mode}: missing composition work'
        if mode == 'dirty-ui':
            assert int(c['recordings']) == 300, 'dirty-ui: missing UI recordings'
            assert int(c['rasters']) > 0 and int(c['ui_flushes']) > 0, 'dirty-ui: missing UI raster work'
        assert 0 < int(c['managed_bytes']) <= int(c['peak_bytes']) <= 1024 ** 3, 'managed allocation budget exceeded'
        image = root / f'{mode}.png'
        extent = re.search(rf'^checkpoint={mode},.*extent=PhysicalSize \{{ width: (\d+), height: (\d+) \}}$', host, re.MULTILINE)
        assert extent, f'{mode}: missing checkpoint extent'
        assert validate_png(image) == tuple(map(int, extent.groups())), f'{mode}: screenshot extent mismatch'
        result[mode] = {f'{kind}_p{p}_us': float(values[f'{kind}_p{p}_us']) for kind, values in [('cpu', c), ('gpu', g)] for p in (50, 95, 99)}
    # Recovery is valid correctness evidence, but an interrupted measured window
    # must not silently qualify performance after failed acquisitions were omitted
    # from the successful-frame distribution. Startup/warmup remains separate.
    interruptions = []
    event_path = root / 'events.txt'
    if event_path.exists():
        for line in event_path.read_text().splitlines():
            frame = re.search(r' mode=(\d+) frame=(\d+) ', line)
            if frame and 0 <= int(frame[1]) < 4 and 60 <= int(frame[2]) < 360:
                if 'event=Occluded(true)' in line or re.search(r'outcome=(Suspended|Retry)', line):
                    interruptions.append(line)
    return {'host': fingerprint, 'measurements': result,
            'measurement_interruptions': interruptions,
            'visibility_recorded': event_path.exists() and bool(event_path.read_text().strip())}


def check_budget(evidence, budget):
    assert evidence.get('visibility_recorded'), 'performance capture missing visibility events'
    assert not evidence.get('measurement_interruptions'), 'performance capture interrupted during measurement'
    assert evidence['host'] == budget['host'], 'budget belongs to a different host/scale/extent/configuration'
    for mode, values in evidence['measurements'].items():
        for name, value in values.items():
            limit = budget['limits'][mode][name]
            assert math.isfinite(limit) and limit > 0, f'{mode}: invalid budget'
            assert value <= limit, f'{mode} {name}: {value:.3f} us exceeds {limit:.3f} us'


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('directory', type=Path)
    parser.add_argument('--require-display-move', action='store_true')
    parser.add_argument('--budget', type=Path)
    parser.add_argument('--write-candidate-budget', type=Path,
                        help='write reviewable 1.5x measured limits; this does not certify a budget')
    args = parser.parse_args()
    evidence = validate(args.directory, args.require_display_move)
    if args.write_candidate_budget:
        budget = {'host': evidence['host'], 'note': 'Candidate only: review against P0 and repeat native runs before approval.',
                  'limits': {mode: {key: max(1., value * 1.5) for key, value in values.items()} for mode, values in evidence['measurements'].items()}}
        args.write_candidate_budget.write_text(json.dumps(budget, indent=2) + '\n')
    if args.budget:
        check_budget(evidence, json.loads(args.budget.read_text()))
        print('PASS native correctness, counters, and supplied host performance budgets')
    else:
        print('PASS native correctness/counter evidence; performance certification PENDING (no host budget supplied)')


if __name__ == '__main__':
    main()
