#!/usr/bin/env python3
"""Finds code nothing uses, in what the compiler can't tell: public Rust,
C++, and dependencies. It goes by names, over every language at once, so what
the C++ side calls through the bridge counts.

  scripts/dead-code.py          one line for each find; exit 1 if there are any

"nowhere" is named by nothing but itself. "only tests" is named by tests
alone: either it's there for them, or its use is gone. It can miss (a dead
`new` shares its name with live ones) but seldom accuses wrongly. What's
meant to be there goes in scripts/dead-code.allow, with why.
"""
import re
import subprocess
import sys
import tomllib
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
WORD = re.compile(r"[A-Za-z_]\w*")
RUST = re.compile(
    r"^\s*pub(?:\([^)]*\))?\s+(?:const\s+|unsafe\s+|async\s+|extern\s+\"C\"\s+)*"
    r"(?:fn|struct|enum|trait|type|const|static)\s+(\w+)"
)
# A function declared in a header; the compiler finds unused ones in a .cpp.
CPP = re.compile(r"^\s*(?:[\w:<>,&*\[\]]+\s+)+[&*]*(\w+)\s*\([^;{]*\)[\w\s]*(?:[;{]|$)")
NOT_CPP = re.compile(r"^\s*(?:return|else|throw|new|delete|case|co_\w+)\b")


def is_test(path: str) -> bool:
    return bool(re.search(r"(^|/)(tests|benches|examples)/|_tests?\.(rs|cpp|h)$|/tests\.rs$", path))


def split_rust(text: str) -> tuple[str, str]:
    """What ships and what `#[cfg(test)]` holds; rustfmt's indents say where
    an item ends."""
    ships, tests, until = [], [], None
    lines = iter(text.splitlines())
    for line in lines:
        if line.strip().startswith("#[cfg(test)]"):
            pad = line[: len(line) - len(line.lstrip())]
            tests.append(line)
            for line in lines:
                tests.append(line)
                if line.startswith(pad + "}") or (
                    line.rstrip().endswith((";", ",")) and not line.startswith(pad + " ")
                ):
                    break
        else:
            ships.append(line)
    return "\n".join(ships), "\n".join(tests)


def without_comments(text: str) -> str:
    text = re.sub(r"/\*.*?\*/", lambda m: "\n" * m[0].count("\n"), text, flags=re.S)
    return re.sub(r"(?<!:)//.*", "", text)


def main() -> int:
    listed = subprocess.run(
        ["git", "ls-files", "-co", "--exclude-standard"], cwd=ROOT, capture_output=True, text=True, check=True
    ).stdout.splitlines()
    kinds = (".rs", ".cpp", ".h", ".mm", ".js", ".mjs", ".html", ".py", ".sh")
    files = [f for f in listed if f.endswith(kinds) and (ROOT / f).is_file()]
    files = [f for f in files if not re.search(r"(^|/)(third_party|vendor|external)/", f)]

    ships, tests, defined = Counter(), Counter(), []
    crate_words: dict[str, set[str]] = {}
    cpp: set[str] = set()
    for f in files:
        raw = (ROOT / f).read_text(errors="replace")
        text = without_comments(raw) if f.endswith((".rs", ".cpp", ".h", ".mm")) else raw
        ours, theirs = split_rust(text) if f.endswith(".rs") else (text, "")
        if is_test(f):
            ours, theirs = "", text
        ships.update(WORD.findall(ours))
        tests.update(WORD.findall(theirs))
        if f.endswith((".cpp", ".h", ".mm")):
            cpp.update(WORD.findall(text))
        if f.startswith("crates/"):
            crate_words.setdefault(f.split("/")[1], set()).update(WORD.findall(text))
        if is_test(f) or not f.endswith((".rs", ".h")):
            continue
        for n, line in enumerate(text.splitlines(), 1):
            m = (RUST if f.endswith(".rs") else CPP).match(line)
            if m and line in ours and "override" not in line and not NOT_CPP.match(line):
                defined.append((f, n, m[1], f.endswith(".rs")))

    allowed = {}
    allow = ROOT / "scripts/dead-code.allow"
    for line in allow.read_text().splitlines() if allow.exists() else []:
        if line.strip() and not line.startswith("#"):
            name, _, why = line.partition(" ")
            allowed[name] = why.strip()

    finds, used = [], set()

    def find(name: str, line: str) -> None:
        if name in allowed:
            used.add(name)
        else:
            finds.append(line)

    times = Counter(name for _, _, name, _ in defined)
    for f, n, name, rust in defined:
        # Each definition names itself once; C++ does so in header and source.
        if ships[name] <= times[name]:
            where = "only tests" if tests[name] else "nowhere"
            find(name, f"{f}:{n}: {name}: {where}")

    # What Rust offers C++ and C++ never asks for.
    bridge = "crates/bl-bridge/src/lib.rs"
    offered = re.search(r'extern "Rust" \{(.*?)\n    \}', (ROOT / bridge).read_text(), re.S)
    for name in re.findall(r"^        (?:unsafe )?fn (\w+)", offered[1] if offered else "", re.M):
        if name not in cpp:
            find(name, f"{bridge}: {name}: offered to C++, which never calls it")

    for crate, words in crate_words.items():
        manifest = ROOT / "crates" / crate / "Cargo.toml"
        if not manifest.exists():
            continue
        cargo = tomllib.loads(manifest.read_text())
        tables = [cargo, *cargo.get("target", {}).values()]
        for t in tables:
            for kind in ("dependencies", "dev-dependencies", "build-dependencies"):
                for dep in t.get(kind, {}):
                    if dep.replace("-", "_") not in words:
                        find(dep, f"crates/{crate}/Cargo.toml: {dep}: a dependency nothing uses")

    for name, why in allowed.items():
        if name not in used:
            finds.append(f"scripts/dead-code.allow: {name}: is used or gone; take the line out")
        if not why:
            finds.append(f"scripts/dead-code.allow: {name}: says no reason")
    print("\n".join(finds) if finds else f"dead code: none in {len(files)} files")
    return bool(finds)


if __name__ == "__main__":
    sys.exit(main())
