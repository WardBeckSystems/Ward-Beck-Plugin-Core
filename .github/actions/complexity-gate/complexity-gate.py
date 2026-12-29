#!/usr/bin/env python3
# Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
"""Fails on a new or grown complex function: the one gate of every Ward-Beck repository (XTM (Ward-Beck XTM console) issue 300).

Why: hundreds of functions were over the usual limits, and nothing stopped more. The ones that are there stay; the gate
holds the line. One copy here, so that the limits and the rules are the same everywhere.

Rule: three measures, each with the default limit of its tool:
- clippy::cognitive_complexity (Rust, limit 25);
- clippy::too_many_arguments (Rust, limit 7);
- ruff C901 (Python, McCabe complexity, limit 10).
A function that is over a limit and is not in the baseline fails, and so does one whose score rose above the baseline.
So does a Python file that ruff cannot read, unless the baseline has it. An `#[allow(...)]` or `# noqa: C901` on a
function (a lookup table) takes it out of the gate. The same words for a whole file or crate (`# ruff: noqa: C901`,
`#![allow(...)]`) take all of it out, with no message.

Only the files that the judged repository tracks count: a submodule is judged in its own repository. Clippy runs over
every Cargo workspace that the tracked Cargo.toml files name, with all features. A tracked .rs file that no crate
holds (an example beside the documents) is checked alone. Rust that Linux does not compile (a condition for Windows
or macOS) is not measured.

A function is known by its file and its name, so a moved or renamed one counts as new. Two limits of this: functions
of one name in one file share an entry, and the baseline keeps a score until it is written again, so a function that
got simpler may grow back to it.

Reads, in the judged repository: .github/complexity-baseline.json; .github/complexity-gate.json if it is there:
    {"skip": {"<folder or file>": "<why it cannot be measured>"},
     "default-features": ["<folder of a workspace whose features cannot all be on; . is the root>"],
     "features": {"<folder of a workspace that builds only with certain features>": ["<feature>"]}}
  and the output of `cargo clippy`, `clippy-driver` and `ruff check`.
Writes: nothing; with --write-baseline, the baseline.
Needs: git; for Rust the toolchain with clippy (another version may score differently); for Python ruff (the
environment variable RUFF names the command, for example "pipx run ruff==0.15.11").
Usage: python3 -I complexity-gate.py [--root <repository>] [--write-baseline]
Exit: 0 nothing new or grown, 1 something is, 2 a tool did not run.
Status: used by the composite action beside this file and by .github/workflows/complexity.yml of Ward-Beck-Plugin-Core.
"""
import argparse
import json
import os
import pathlib
import re
import shlex
import subprocess
import sys
import tempfile

RUST_LINTS = ("clippy::cognitive_complexity", "clippy::too_many_arguments")
BASELINE = ".github/complexity-baseline.json"
CONFIGURATION = ".github/complexity-gate.json"
# warnings only, whatever the code itself denies: the gate judges its own two lints and nothing else
LINT_FLAGS = ["--cap-lints=warn"] + [word for lint in RUST_LINTS for word in ("-W", lint)]


def run(command, folder):
    """Runs a tool in `folder` and gives what it wrote. Why: a tool that fails must not read as a pass."""
    try:
        result = subprocess.run(command, cwd=folder, capture_output=True, text=True)
    except OSError as error:
        tool_failure(command[0], str(error))
    return result.returncode, result.stdout, result.stderr


def tool_failure(tool, errors):
    """Says which tool did not run, and ends with exit 2."""
    print(f"complexity gate: {tool} did not run\n{errors[-6000:]}")
    raise SystemExit(2)


def read_configuration(root):
    """Gives (the skipped folders and files with their reasons, {workspace: the features it is checked with}).

    A workspace that is not named is checked with all its features; an empty list means its default features."""
    path = root / CONFIGURATION
    settings = json.loads(path.read_text(encoding="utf-8")) if path.exists() else {}
    features = {folder: [] for folder in settings.get("default-features", [])}
    features.update(settings.get("features", {}))
    return settings.get("skip", {}), features


def skipped(name, skip):
    """Says whether the file or folder `name` is in a skipped folder, or is a skipped file."""
    return any(name == entry or name.startswith(entry.rstrip("/") + "/") for entry in skip)


def tracked_files(root):
    """Gives the files that the repository tracks (a submodule shows as one folder, not as its files)."""
    code, output, errors = run(["git", "ls-files", "-z"], root)
    if code:
        tool_failure("git ls-files", errors)
    return {name for name in output.split("\0") if name and (root / name).is_file()}


def function_name(file_lines, line_number):
    """Gives the name of the function at or above `line_number` (1 is the first line)."""
    for line in reversed(file_lines[:line_number]):
        found = re.search(r"\bfn\s+(\w+)|\bdef\s+(\w+)", line)
        if found:
            return found.group(1) or found.group(2)
    return "?"


def rust_workspaces(root, files):
    """Gives the root folder of each Cargo workspace of the repository.

    Why: `cargo clippy --workspace` does not reach a crate that has a workspace of its own."""
    folders = set()
    for name in sorted(files):
        if pathlib.PurePosixPath(name).name != "Cargo.toml":
            continue
        command = ["cargo", "locate-project", "--workspace", "--message-format", "plain", "--manifest-path", name]
        code, output, errors = run(command, root)
        if code:
            tool_failure(f"cargo locate-project of {name}", errors)
        folders.add(pathlib.Path(output.strip()).parent)
    return sorted(folders)


def clippy_findings(root, folder, output, files):
    """Gives (lint, file, line, score) from the messages of the Clippy run over the code in `folder`."""
    found = set()
    for text in output.splitlines():
        message = json.loads(text) if text.startswith("{") else {}
        # cargo wraps the compiler's message; clippy-driver writes it as it is
        message = message.get("message") if message.get("reason") else message
        message = message if isinstance(message, dict) else {}
        lint = (message.get("code") or {}).get("code")
        if lint not in RUST_LINTS:
            continue
        span = next(span for span in message["spans"] if span["is_primary"])
        score = int(re.search(r"\((\d+)/\d+\)", message["message"]).group(1))
        # Clippy names a file from its workspace's folder, or with the whole path when it is outside it
        path = (folder / span["file_name"]).resolve()
        name = path.relative_to(root).as_posix() if path.is_relative_to(root) else None
        if name in files:
            found.add((lint, name, span["line_start"], score))
    return found


def compiler_errors(output):
    """Gives the compile errors in Clippy's messages (cargo writes them to its output, not to its error text)."""
    errors = []
    for text in output.splitlines():
        message = json.loads(text).get("message") if text.startswith("{") else None
        if isinstance(message, dict) and message.get("level") == "error":
            errors.append(message.get("rendered") or message["message"])
    return "".join(errors)


def workspace_findings(root, folder, features):
    """Runs Clippy over one workspace and gives its output."""
    command = ["cargo", "clippy", "--workspace", "--all-targets", "--message-format=json",
               "--manifest-path", str(folder / "Cargo.toml"),
               # one build folder for all the workspaces, so that a dependency is checked once
               "--target-dir", os.environ.get("CARGO_TARGET_DIR") or str(root / "target/complexity")]
    if features is None:
        command.append("--all-features")
    elif features:
        command += ["--features", ",".join(features)]
    code, output, errors = run(command + ["--"] + LINT_FLAGS, root)
    if code:
        tool_failure(f"cargo clippy in {folder}", errors + compiler_errors(output))
    return output


def loose_rust_files(root, files, skip):
    """Gives the tracked .rs files that no crate holds: there is no Cargo.toml in a folder above them."""
    crates = [pathlib.PurePosixPath(name).parent for name in files if pathlib.PurePosixPath(name).name == "Cargo.toml"]
    return sorted(name for name in files if name.endswith(".rs") and not skipped(name, skip)
                  and not any(crate in pathlib.PurePosixPath(name).parents for crate in crates))


def loose_findings(root, name):
    """Checks one .rs file that no crate holds, as a library of its own, and gives Clippy's output."""
    with tempfile.TemporaryDirectory() as folder:
        command = ["clippy-driver", "--edition", "2021", "--crate-type", "lib", "--crate-name", "loose_file",
                   "--emit", "metadata", "--error-format", "json", "--out-dir", folder, name] + LINT_FLAGS
        code, output, errors = run(command, root)
    if code:
        tool_failure(f"clippy-driver on {name} (a file of no crate; skip it in {CONFIGURATION} if it cannot be built)",
                     errors)
    # clippy-driver writes its messages to the error stream
    return errors


def rust_findings(root, files, skip, features):
    """Gives (lint, file, line, score) for each Rust function over a limit."""
    found = set()
    judged = {name for name in files if not skipped(name, skip)}
    for folder in rust_workspaces(root, judged):
        relative = folder.relative_to(root).as_posix() if folder.is_relative_to(root) else str(folder)
        print(f"complexity gate: Clippy over {relative}", flush=True)
        output = workspace_findings(root, folder, features.get(relative))
        # a set: the library and its test build, or two workspaces, can report one place
        found |= clippy_findings(root, folder, output, judged)
    for name in loose_rust_files(root, files, skip):
        print(f"complexity gate: Clippy over the file {name}", flush=True)
        found |= clippy_findings(root, root, loose_findings(root, name), judged)
    return found


def python_findings(root, files, skip):
    """Gives (lint, file, line, score) for each Python function over the limit, and for each file ruff cannot read."""
    python_files = sorted(name for name in files if name.endswith((".py", ".pyw")) and not skipped(name, skip))
    if not python_files:
        return set()
    command = shlex.split(os.environ.get("RUFF", "ruff"))
    command += ["check", "--isolated", "--no-cache", "--target-version", "py313", "--select", "C901", "--output-format", "json", "--"]
    code, output, errors = run(command + python_files, root)
    # ruff: 0 nothing found, 1 something found; with no list on its output it did not run
    if code not in (0, 1) or not output.startswith("["):
        tool_failure("ruff", errors)
    found = set()
    for item in json.loads(output):
        name = pathlib.Path(item["filename"]).resolve().relative_to(root).as_posix()
        score = re.search(r"\((\d+) > \d+\)", item["message"])
        if score:
            found.add(("ruff C901", name, item["location"]["row"], int(score.group(1))))
        else:
            # a syntax error: ruff reports it whatever is selected, and cannot measure that file
            found.add(("ruff cannot read", name, 0, 1))
    return found


def by_function(root, findings):
    """Gives {"lint | file | function": the scores, highest first}. Why: line numbers move with each change."""
    lines_of = {}
    table = {}
    for lint, name, line_number, score in findings:
        if name not in lines_of:
            lines_of[name] = (root / name).read_text(encoding="utf-8", errors="replace").splitlines()
        function = function_name(lines_of[name], line_number) if line_number else "the whole file"
        table.setdefault(f"{lint} | {name} | {function}", []).append(score)
    return {key: sorted(scores, reverse=True) for key, scores in sorted(table.items())}


def worse(now, baseline):
    """Gives one line for each function that is new or grown against the baseline."""
    problems = []
    for key, scores in now.items():
        before = baseline.get(key, [])
        if len(scores) > len(before) or any(score > old for score, old in zip(scores, before)):
            problems.append(f"{key}: now {scores}, baseline {before or 'none'}")
    return problems


def main(arguments=None):
    """Measures the repository, then writes the baseline or compares with it."""
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--root", default=".", help="the repository to judge")
    parser.add_argument("--write-baseline", action="store_true", help="record the functions that are over a limit now")
    options = parser.parse_args(arguments)
    root = pathlib.Path(options.root).resolve()
    skip, features = read_configuration(root)
    for entry, reason in skip.items():
        print(f"complexity gate: NOT MEASURED {entry}: {reason}")
    files = tracked_files(root)
    now = by_function(root, rust_findings(root, files, skip, features) | python_findings(root, files, skip))
    path = root / BASELINE
    if options.write_baseline:
        path.parent.mkdir(exist_ok=True)
        path.write_text(json.dumps(now, indent=1) + "\n", encoding="utf-8")
        print(f"complexity gate: {len(now)} functions written to {BASELINE}")
        return 0
    baseline = json.loads(path.read_text(encoding="utf-8")) if path.exists() else {}
    problems = worse(now, baseline)
    for problem in problems:
        print(f"FAIL {problem}")
    gone = sum(1 for key in baseline if key not in now)
    print(f"complexity gate: {len(now)} functions over a limit, {len(problems)} new or grown, {gone} of the baseline no longer over")
    if problems:
        print("Make the function smaller. Only with a reason: write the baseline again (--write-baseline; how, in the\n"
              "read-me of Ward-Beck-Plugin-Core). The baseline as it would be now:")
        print(json.dumps(now, indent=1))
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
