#!/usr/bin/env python3
# Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
"""Tests of complexity-gate.py: what it has to refuse.

Why: on a tree with nothing new the gate passes, so CI (Continuous Integration) alone does not see it stop working.
The first tests give the tools' answers; `EndToEnd` runs the real ruff, git, cargo and clippy on a repository it makes.

Usage: python3 -I test_complexity_gate.py
"""
import contextlib
import importlib.util
import io
import json
import pathlib
import shlex
import shutil
import os
import subprocess
import tempfile
import unittest
from unittest import mock

SOURCE = pathlib.Path(__file__).with_name("complexity-gate.py")
SPECIFICATION = importlib.util.spec_from_file_location("complexity_gate", SOURCE)
gate = importlib.util.module_from_spec(SPECIFICATION)
SPECIFICATION.loader.exec_module(gate)

ROOT = pathlib.Path("/repository")
TRACKED = {"utils/gpu/src/gpu.rs", "host/tests/listeners.py"}


def clippy_line(file_name, level="warning", code="clippy::cognitive_complexity", message="too complex (41/25)"):
    """Gives one line of `cargo clippy --message-format=json`."""
    return json.dumps({"reason": "compiler-message", "message": {
        "code": {"code": code}, "level": level, "message": message, "rendered": message,
        "spans": [{"is_primary": True, "file_name": file_name, "line_start": 7}]}})


def python_answer(code, items):
    """Runs python_findings with a ruff that exits `code` and writes `items`."""
    output = items if isinstance(items, str) else json.dumps(items)
    with mock.patch.object(gate, "run", return_value=(code, output, "")), contextlib.redirect_stdout(io.StringIO()):
        return gate.python_findings(ROOT, TRACKED, {})


def ruff_item(message):
    return {"filename": str(ROOT / "host/tests/listeners.py"), "location": {"row": 3}, "message": message}


class Comparison(unittest.TestCase):
    def test_new_grown_and_second_of_a_name_fail(self):
        self.assertEqual(len(gate.worse({"new": [30]}, {})), 1)
        self.assertEqual(len(gate.worse({"grown": [31]}, {"grown": [30]})), 1)
        self.assertEqual(len(gate.worse({"second": [30, 26]}, {"second": [30]})), 1)

    def test_the_same_and_a_lower_score_pass(self):
        self.assertEqual(gate.worse({"same": [30], "lower": [27]}, {"same": [30], "lower": [30]}), [])


class Rust(unittest.TestCase):
    def test_a_file_is_named_from_the_folder_of_its_workspace(self):
        expected = {("clippy::cognitive_complexity", "utils/gpu/src/gpu.rs", 7, 41)}
        self.assertEqual(gate.clippy_findings(ROOT, ROOT / "utils/gpu", clippy_line("src/gpu.rs"), TRACKED), expected)
        whole = str(ROOT / "utils/gpu/src/gpu.rs")
        self.assertEqual(gate.clippy_findings(ROOT, ROOT / "apps/worker", clippy_line(whole), TRACKED), expected)

    def test_a_file_that_is_not_tracked_is_not_judged(self):
        self.assertEqual(gate.clippy_findings(ROOT, ROOT, clippy_line("core/src/lib.rs"), TRACKED), set())
        self.assertEqual(gate.clippy_findings(ROOT, ROOT, clippy_line("/elsewhere/lib.rs"), TRACKED), set())

    def test_a_compile_error_is_shown(self):
        line = clippy_line("src/gpu.rs", level="error", code="E0308", message="mismatched types")
        self.assertIn("mismatched types", gate.compiler_errors(line))

    def test_a_file_of_no_crate_is_found_and_a_skipped_one_is_not(self):
        files = {"crate/Cargo.toml", "crate/src/lib.rs", "docs/example.rs", "other/example.rs"}
        self.assertEqual(gate.loose_rust_files(ROOT, files, {"other": "reason"}), ["docs/example.rs"])


class Configuration(unittest.TestCase):
    def test_features_are_read_for_each_workspace(self):
        with tempfile.TemporaryDirectory() as folder:
            root = pathlib.Path(folder)
            (root / ".github").mkdir()
            settings = {"default-features": ["."], "features": {"aax/rust": ["m404"]}}
            (root / gate.CONFIGURATION).write_text(json.dumps(settings), encoding="utf-8")
            self.assertEqual(gate.read_configuration(root), ({}, {".": [], "aax/rust": ["m404"]}))


class Python(unittest.TestCase):
    def test_a_score_is_read(self):
        found = python_answer(1, [ruff_item("`check` is too complex (13 > 10)")])
        self.assertEqual(found, {("ruff C901", "host/tests/listeners.py", 3, 13)})

    def test_a_syntax_error_is_a_finding_and_a_ruff_that_did_not_run_ends_with_exit_2(self):
        self.assertEqual(python_answer(1, [ruff_item("Expected a parameter")]),
                         {("ruff cannot read", "host/tests/listeners.py", 0, 1)})
        for code, items in ((1, ""), (2, "")):
            with self.assertRaises(SystemExit) as raised:
                python_answer(code, items)
            self.assertEqual(raised.exception.code, 2)


def python_function(branches):
    """Gives a Python function with a complexity of `branches` + 1."""
    return "def complex_one(value):\n" + "".join(f"    if value == {number}:\n        return {number}\n"
                                                 for number in range(branches)) + "    return 0\n"


class EndToEnd(unittest.TestCase):
    """A repository with a baseline of nothing, then a complex function in it: the gate has to say no."""

    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = pathlib.Path(temporary.name).resolve()
        subprocess.run(["git", "init", "-q", str(self.root)], check=True)

    def verdict(self, files):
        for name, content in files.items():
            (self.root / name).parent.mkdir(parents=True, exist_ok=True)
            (self.root / name).write_text(content, encoding="utf-8")
        subprocess.run(["git", "-C", str(self.root), "add", "-A"], check=True)
        with contextlib.redirect_stdout(io.StringIO()) as output:
            code = gate.main(["--root", str(self.root)])
        return code, output.getvalue()

    @unittest.skipUnless(shutil.which(shlex.split(os.environ.get("RUFF", "ruff"))[0]), "no ruff")
    def test_a_new_complex_python_function_fails(self):
        self.assertEqual(self.verdict({"simple.py": python_function(2)})[0], 0)
        code, output = self.verdict({"complex.py": python_function(12)})
        self.assertEqual(code, 1)
        self.assertIn("FAIL ruff C901 | complex.py | complex_one: now [13]", output)

    @unittest.skipUnless(shutil.which("clippy-driver"), "no clippy")
    def test_a_new_rust_function_with_too_many_arguments_fails_in_a_crate_and_alone(self):
        many = "#![deny(warnings)]\npub fn many(" + ", ".join(f"a{number}: u8" for number in range(8)) + ") {}\n"
        manifest = '[package]\nname = "sample"\nversion = "1.0.0"\nedition = "2021"\n\n[workspace]\n'
        code, output = self.verdict({"rust/Cargo.toml": manifest, "rust/src/lib.rs": many, "docs/example.rs": many,
                                     ".gitignore": "target/\nCargo.lock\n"})
        self.assertEqual(code, 1, output)
        self.assertIn("FAIL clippy::too_many_arguments | rust/src/lib.rs | many: now [8]", output)
        self.assertIn("FAIL clippy::too_many_arguments | docs/example.rs | many: now [8]", output)


if __name__ == "__main__":
    unittest.main()
