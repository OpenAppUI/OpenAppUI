"""Evidence-gate regressions, using explicitly synthetic fixture data."""
import csv
import struct
import zlib
import tempfile
import unittest
from pathlib import Path
from check_metal_matrix import MODES, check_budget, validate


def png(raw=b'\0\x11\x22\x33\xff', width=1, height=1):
    def chunk(kind, data):
        return struct.pack('>I', len(data)) + kind + data + struct.pack('>I', zlib.crc32(kind + data))
    return (b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', width, height, 8, 6, 0, 0, 0))
            + chunk(b'IDAT', zlib.compress(raw)) + chunk(b'IEND', b''))


class EvidenceTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        (self.root / 'events.txt').write_text('elapsed=0s mode=0 frame=0 deferred=0 event=Occluded(false)\n')
        (self.root / 'status.txt').write_text('PASS native Metal matrix\ntimestamp_supported=true\ndropped_timestamps=0\ndisplay_move=NOT RUN\n')
        (self.root / 'host.txt').write_text('adapter=synthetic-test-fixture\ninitial_scale=2\ninitial_extent=1280x840\nconfiguration=test\n')
        with (self.root / 'host.txt').open('a') as host:
            for mode in MODES:
                host.write(f'checkpoint={mode}, scale=1, extent=PhysicalSize {{ width: 1, height: 1 }}\n')
        self.cpu = []
        for mode in MODES:
            self.cpu.append(dict(mode=mode, cpu_n=300, cpu_p50_us=1, cpu_p95_us=2, cpu_p99_us=3,
                recordings=0, rasters=0, ui_flushes=0, composition_submissions=300, presents=300, compositions=0,
                composition_pixels=0, managed_bytes=100, peak_bytes=200))
            if mode != 'idle-expose':
                self.cpu[-1].update(compositions=300, composition_pixels=300)
            if mode == 'dirty-ui':
                self.cpu[-1].update(recordings=300, rasters=300, ui_flushes=300)
            (self.root / f'{mode}.png').write_bytes(png())
        self.raw = [dict(mode=m, frame=mi * 360 + i + 61, microseconds=1 if i < 150 else 2 if i < 285 else 3)
                    for mi, m in enumerate(MODES) for i in range(300)]
        for kind in ('cpu', 'gpu'):
            self.write(f'{kind}-samples.csv', self.raw)
        self.write_cpu()
        self.write('gpu-timings.csv', [dict(mode=m, gpu_n=300, gpu_p50_us=1, gpu_p95_us=2, gpu_p99_us=3) for m in MODES])

    def test_missing_visibility_does_not_certify_performance(self):
        (self.root / 'events.txt').unlink()
        evidence = validate(self.root)
        with self.assertRaisesRegex(AssertionError, 'missing visibility'):
            check_budget(evidence, {'host': evidence['host'], 'limits': evidence['measurements']})

    def test_measurement_occlusion_preserves_correctness_but_rejects_budget(self):
        (self.root / 'events.txt').write_text(
            'elapsed=2s mode=0 frame=81 deferred=0 event=Occluded(true)\n')
        evidence = validate(self.root)
        with self.assertRaisesRegex(AssertionError, 'interrupted'):
            check_budget(evidence, {'host': evidence['host'], 'limits': evidence['measurements']})

    def test_failed_measured_acquisition_cannot_disappear_from_budget(self):
        for outcome in ('Suspended', 'Retry'):
            with self.subTest(outcome=outcome):
                (self.root / 'events.txt').write_text(
                    f'elapsed=2s mode=1 frame=100 deferred=1 outcome={outcome} extent=test\n')
                evidence = validate(self.root)
                with self.assertRaisesRegex(AssertionError, 'interrupted'):
                    check_budget(evidence, {'host': evidence['host'], 'limits': evidence['measurements']})

    def test_startup_occlusion_does_not_invalidate_later_measurements(self):
        (self.root / 'events.txt').write_text(
            'elapsed=0s mode=0 frame=0 deferred=0 event=Occluded(true)\n'
            'elapsed=0s mode=0 frame=0 deferred=1 outcome=Suspended extent=test\n')
        evidence = validate(self.root)
        check_budget(evidence, {'host': evidence['host'], 'limits': evidence['measurements']})

    def write(self, name, rows):
        with (self.root / name).open('w') as output:
            writer = csv.DictWriter(output, rows[0].keys())
            writer.writeheader()
            writer.writerows(rows)

    def write_cpu(self):
        self.write('timings.csv', self.cpu)

    def test_complete_evidence_passes(self):
        self.assertEqual(set(validate(self.root)['measurements']), set(MODES))

    def test_vulkan_validation_settings_bind_the_host_budget(self):
        status = self.root / 'status.txt'
        status.write_text(status.read_text().replace('native Metal', 'native GPU'))
        host = self.root / 'host.txt'
        host.write_text(host.read_text() + 'vulkan_layers=unset\nvulkan_sync_validation=unset\n')
        evidence = validate(self.root)
        budget = {'host': evidence['host'], 'limits': evidence['measurements']}
        check_budget(evidence, budget)
        host.write_text(host.read_text().replace('vulkan_layers=unset',
                                                 'vulkan_layers=VK_LAYER_KHRONOS_validation'))
        with self.assertRaisesRegex(AssertionError, 'different host'):
            check_budget(validate(self.root), budget)

    def test_raw_samples_are_required_for_both_clocks(self):
        for kind in ('cpu', 'gpu'):
            path = self.root / f'{kind}-samples.csv'
            data = path.read_bytes()
            path.unlink()
            with self.assertRaises(FileNotFoundError):
                validate(self.root)
            path.write_bytes(data)

    def test_raw_sample_corruption(self):
        for kind in ('cpu', 'gpu'):
            for change in ('missing', 'duplicate', 'nan', 'negative', 'wrong-mode', 'wrong-frame'):
                with self.subTest(kind=kind, change=change):
                    rows = [dict(row) for row in self.raw]
                    if change == 'missing':
                        rows.pop()
                    elif change == 'duplicate':
                        rows[-1] = dict(rows[-2])
                    elif change in ('nan', 'negative'):
                        rows[-1]['microseconds'] = 'nan' if change == 'nan' else -1
                    elif change == 'wrong-mode':
                        rows[-1]['mode'] = 'unknown'
                    else:
                        rows[-1]['frame'] += 10000
                    self.write(f'{kind}-samples.csv', rows)
                    with self.assertRaises(AssertionError):
                        validate(self.root)
                    self.write(f'{kind}-samples.csv', self.raw)

    def test_percentiles_are_recomputed_from_samples(self):
        for kind in ('cpu', 'gpu'):
            path = self.root / f'{kind}-timings.csv' if kind == 'gpu' else self.root / 'timings.csv'
            original = path.read_bytes()
            with path.open() as source:
                rows = list(csv.DictReader(source))
            rows[0][f'{kind}_p99_us'] = 4
            self.write(path.name, rows)
            with self.assertRaisesRegex(AssertionError, 'summary disagrees'):
                validate(self.root)
            path.write_bytes(original)

    def test_truncated_corrupt_and_invalid_pngs(self):
        valid = png()
        corrupt = bytearray(valid)
        corrupt[29] ^= 1
        for data in (valid[:8], valid[:-1], bytes(corrupt), png(raw=b'\0'), png(raw=b'\5abcd'), png(width=0)):
            with self.subTest(data=data):
                (self.root / 'idle-expose.png').write_bytes(data)
                with self.assertRaises(AssertionError):
                    validate(self.root)
        (self.root / 'idle-expose.png').write_bytes(valid)
        validate(self.root)

    def test_capture_dimensions_must_match_checkpoint(self):
        (self.root / 'idle-expose.png').write_bytes(png(raw=b'\0' + b'\0' * 8, width=2))
        with self.assertRaisesRegex(AssertionError, 'extent mismatch'):
            validate(self.root)

    def test_workloads_must_do_their_expected_work(self):
        for index, key in ((1, 'compositions'), (1, 'composition_pixels'),
                           (2, 'recordings'), (2, 'rasters'), (2, 'ui_flushes'), (3, 'compositions')):
            with self.subTest(mode=MODES[index], key=key):
                original = self.cpu[index][key]
                self.cpu[index][key] = 0
                self.write_cpu()
                with self.assertRaises(AssertionError):
                    validate(self.root)
                self.cpu[index][key] = original
        self.write_cpu()

    def test_historical_composition_counter_alias(self):
        for row in self.cpu:
            row['submissions'] = row.pop('composition_submissions')
        self.write_cpu()
        validate(self.root)
        self.cpu[0]['submissions'] = 301
        self.write_cpu()
        with self.assertRaisesRegex(AssertionError, 'composition submission mismatch'):
            validate(self.root)

    def test_requires_real_run_completion(self):
        (self.root / 'status.txt').unlink()
        with self.assertRaises(FileNotFoundError):
            validate(self.root)

    def test_rejects_missing_samples_and_clean_ui_work(self):
        for key, value in [('cpu_n', 299), ('rasters', 1), ('ui_flushes', 1), ('composition_submissions', 301)]:
            with self.subTest(key=key):
                old = self.cpu[1][key]
                self.cpu[1][key] = value
                self.write_cpu()
                with self.assertRaises(AssertionError):
                    validate(self.root)
                self.cpu[1][key] = old

    def test_requires_actual_display_move_when_requested(self):
        with self.assertRaisesRegex(AssertionError, 'display move'):
            validate(self.root, require_move=True)

    def test_rejects_nonfinite_timing_and_excess_memory(self):
        for key, value in [('cpu_p99_us', 'nan'), ('peak_bytes', 2 * 1024 ** 3)]:
            old = self.cpu[0][key]
            self.cpu[0][key] = value
            self.write_cpu()
            with self.assertRaises(AssertionError):
                validate(self.root)
            self.cpu[0][key] = old

    def test_budget_checks_host_and_every_workload(self):
        evidence = validate(self.root)
        budget = {'host': evidence['host'], 'limits': {mode: {key: value * 2 for key, value in values.items()} for mode, values in evidence['measurements'].items()}}
        check_budget(evidence, budget)
        budget['limits']['glass-viewport']['gpu_p99_us'] = 1
        with self.assertRaisesRegex(AssertionError, 'glass-viewport'):
            check_budget(evidence, budget)
        budget['host'] = 'another GPU'
        with self.assertRaisesRegex(AssertionError, 'different host'):
            check_budget(evidence, budget)


if __name__ == '__main__':
    unittest.main()
