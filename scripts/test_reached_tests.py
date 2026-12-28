#!/usr/bin/env python3
"""Self-test of scripts/reached_tests.py, on a small test program of its own; needs rustc."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import reached_tests as reached

SOURCE = """\
pub fn sign(n: i64) -> &'static str {
    if n < 0 {
        return "below" ;
    }
    match n {
        0 => "zero",
        _ => "above",
    }
}
pub fn twice<T: Clone>(value: &T) -> (T, T) {
    let copy = || value.clone();
    (copy(), copy())
}
pub fn unused(n: i64) -> i64 {
    n + 1
}
#[test]
fn below() {
    assert_eq!(sign(-1), "below");
}
#[test]
fn zero() {
    assert_eq!(sign(0), "zero");
    twice(&1u8);
}
#[test]
fn starts_itself() {
    if std::env::args().any(|arg| arg == "--ignored") {
        return;
    }
    twice(&"text");
    let own = std::env::current_exe().unwrap();
    assert!(std::process::Command::new(own).args(["--exact", "zero"]).status().unwrap().success());
}
#[test]
fn stops_without_a_profile() {
    sign(1);
    std::process::abort();
}
"""


def mutant(function, line, text, genre="BinaryOperator"):
    lines = SOURCE.split("\n")
    first, last = function
    column = lines[line - 1].index(text) + 1
    return {"file": "a.rs", "genre": genre, "replacement": "",
            "function": {"function_name": "", "span": {"start": {"line": first, "column": 1}, "end": {"line": last, "column": 2}}},
            "span": {"start": {"line": line, "column": column}, "end": {"line": line, "column": column + len(text)}}}


class ReachedTests(unittest.TestCase):
    def test_the_tests_that_reach_a_place_are_found(self):
        mutants = [mutant((1, 9), 2, "if n < 0 {", "FnValue"), mutant((1, 9), 2, "<"), mutant((1, 9), 3, '"below"'),
                   mutant((1, 9), 6, '"zero"'), mutant((1, 9), 6, "0 =>", "MatchArm"), mutant((10, 13), 12, "(copy(), copy())"),
                   mutant((10, 13), 11, "value.clone()"), mutant((14, 16), 15, "+")]
        with tempfile.TemporaryDirectory() as name:
            folder = Path(name)
            for part in ("tests", "layouts"):
                (folder / part).mkdir()
            (folder / "a.rs").write_text(SOURCE)
            subprocess.run(["rustc", "--edition=2021", "--test", "-C", "instrument-coverage", "-A", "warnings",
                            f"--remap-path-prefix={folder}/=", "-o", str(folder / "a"), str(folder / "a.rs")],
                           cwd=reached.ROOT, check=True)  # the workspace's own toolchain
            codes = {}
            for test in ("below", "zero", "starts_itself", "stops_without_a_profile"):
                env = dict(os.environ, REACHED_CRATES="", REACHED_FOLDER=name, NEXTEST_BINARY_ID="a", NEXTEST_TEST_NAME=test)
                codes[test] = subprocess.run([sys.executable, reached.__file__, str(folder / "a"), "--exact", test],
                                             env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode
            result = reached.match(folder, mutants)
        self.assertEqual([codes[test] == 0 for test in codes], [True, True, True, False])
        self.assertEqual({(binary, test) for binary, test, _ in result["tests"]}, {("a", test) for test in codes})
        names = [test for _, test, _ in result["tests"]]
        found = [{names[at] for at in range(len(names)) if int(bits, 16) >> at & 1} for bits in result["reached"]]
        both, twice = {"below", "zero", "starts_itself"}, {"zero", "starts_itself"}
        self.assertEqual(found, [both, both, {"below"}, twice, both, twice, twice, set()])


if __name__ == "__main__":
    unittest.main()
