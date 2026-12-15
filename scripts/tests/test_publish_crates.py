import importlib.util
import unittest
from datetime import datetime, timedelta, timezone
from pathlib import Path

spec = importlib.util.spec_from_file_location(
    "publish_crates", Path(__file__).resolve().parents[1] / "publish_crates.py")
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)


def meta(packages, edges):
    """packages: (name, publishable); edges: (from, to, kind) with kind None/"build"/"dev"."""
    pkgs = [{"id": f"{n} 1.0.0", "name": n, "version": "1.0.0", "publish": None if p else []}
            for n, p in packages]
    nodes = {f"{n} 1.0.0": [] for n, _ in packages}
    for a, b, kind in edges:
        nodes[f"{a} 1.0.0"].append({"pkg": f"{b} 1.0.0", "dep_kinds": [{"kind": kind}]})
    return {"packages": pkgs, "workspace_members": list(nodes),
            "resolve": {"nodes": [{"id": i, "deps": d} for i, d in nodes.items()]}}


class PublishOrderTests(unittest.TestCase):
    def test_dependencies_come_first_and_unpublished_crates_are_left_out(self):
        order = module.publish_order(meta(
            [("openapp", True), ("openapp-paint", True), ("openapp-skia-safe", True),
             ("openapp-skia-bindings", True), ("xtask", False), ("dev-helper", True)],
            [("openapp", "openapp-paint", None), ("openapp-paint", "openapp-skia-safe", None),
             ("openapp-skia-safe", "openapp-skia-bindings", "build"), ("xtask", "openapp", None),
             # A dev-dependency never orders a publish (it would be a cycle otherwise).
             ("dev-helper", "openapp", None), ("openapp-paint", "dev-helper", "dev")]))
        names = [n for n, _ in order]
        self.assertNotIn("xtask", names)
        for before, after in [("openapp-skia-bindings", "openapp-skia-safe"),
                              ("openapp-skia-safe", "openapp-paint"), ("openapp-paint", "openapp"),
                              ("openapp", "dev-helper")]:
            self.assertLess(names.index(before), names.index(after), f"{before} before {after}")

    def test_a_cycle_is_refused(self):
        with self.assertRaises(SystemExit):
            module.publish_order(meta([("a", True), ("b", True)], [("a", "b", None), ("b", "a", None)]))


class RegistryTests(unittest.TestCase):
    def test_sparse_index_paths(self):
        self.assertEqual(module.index_path("ab"), "2/ab")
        self.assertEqual(module.index_path("abc"), "3/a/abc")
        self.assertEqual(module.index_path("OpenApp-Winit"), "op/en/openapp-winit")

    def test_rate_limit_waits_until_the_named_time(self):
        later = datetime.now(timezone.utc) + timedelta(minutes=9)
        stderr = ("error: failed to publish to registry at https://crates.io\n\nCaused by:\n  the remote "
                  "server responded with an error (status 429 Too Many Requests): You have published too "
                  f"many new crates in a short period of time. Please try again after "
                  f"{later.strftime('%a, %d %b %Y %H:%M:%S GMT')} or email help@crates.io")
        wait = module.retry_after(stderr)
        self.assertTrue(8 * 60 < wait < 10 * 60, wait)
        self.assertIsNone(module.retry_after("error: some other failure"))


if __name__ == "__main__":
    unittest.main()
