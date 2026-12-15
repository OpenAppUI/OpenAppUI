"""Native exit status alone cannot prove GPU validation succeeded."""
import unittest
from run_native_checked import verdict

VALIDATION = 'Metal API Validation Enabled\nMetal GPU Validation Enabled\n'


class NativeDiagnosticsTests(unittest.TestCase):
    def test_clean_validated_command_passes(self):
        self.assertEqual(verdict(0, VALIDATION + 'PASS checkpoints\n'), 0)

    def test_nonzero_command_cannot_pass(self):
        self.assertEqual(verdict(101, VALIDATION), 101)

    def test_validation_must_actually_be_enabled(self):
        for output in ('PASS', 'Metal API Validation Enabled', 'Metal GPU Validation Enabled'):
            self.assertNotEqual(verdict(0, output), 0)

    def test_logged_gpu_errors_fail_even_when_process_succeeds(self):
        for error in ('Shader compilation error', 'Error Domain=org.skia.ganesh Code=1',
                      'Validation Error', 'validation failed',
                      'Execution of the command buffer was aborted',
                      'validateRenderPass:123: failed assertion'):
            with self.subTest(error=error):
                self.assertNotEqual(verdict(0, VALIDATION + error + '\nPASS checkpoints'), 0)


if __name__ == '__main__':
    unittest.main()
