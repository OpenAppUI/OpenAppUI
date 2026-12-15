#!/usr/bin/env python3
"""Compatibility entry point; the shared known-red controls own every verdict case."""
import unittest
from test_known_red import *  # noqa: F403

if __name__ == "__main__":
    unittest.main(verbosity=2)
