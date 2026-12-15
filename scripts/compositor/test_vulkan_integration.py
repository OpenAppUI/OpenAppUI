import unittest
from run_vulkan_integration import verdict


class VulkanVerdictTests(unittest.TestCase):
    def test_validation_evidence_required_for_gpu(self):
        self.assertEqual(verdict(0, 'VK_LAYER_KHRONOS_validation', True), 0)
        self.assertNotEqual(verdict(0, 'PASS', True), 0)
        self.assertEqual(verdict(0, 'PASS', False), 0)

    def test_failures_cannot_be_hidden_by_success_exit(self):
        for message in ('ERROR native failure', 'VUID-vkQueueSubmit', 'Validation Error'):
            self.assertNotEqual(verdict(0, 'VK_LAYER_KHRONOS_validation\n' + message, True), 0)
        self.assertEqual(verdict(101, 'VK_LAYER_KHRONOS_validation', True), 101)
