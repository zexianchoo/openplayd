"""Check the structure documented in AGENTS.md against the Git index."""
import re
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PREFIXES = ("src/", "tests/", "scripts/", ".github/workflows/",
            "openspec/changes/", "openspec/specs/")


def expected_rows(files):
    rows = set()
    for path in files:
        if path.startswith("openspec/changes/archive/"):
            continue
        for prefix in PREFIXES:
            if path.startswith(prefix):
                name, slash, _ = path[len(prefix):].partition("/")
                if name != ".gitkeep":
                    rows.add(prefix + name + slash)
    return rows


def main():
    files = subprocess.check_output(["git", "ls-files", "-z"], cwd=ROOT)
    expected = expected_rows(files.decode().split("\0"))
    text = (ROOT / "AGENTS.md").read_text(encoding="utf-8")
    rows = re.findall(r"^\| `([^`]+)` \| [^|\n]+ \|$", text, re.MULTILINE)
    documented = set(rows)
    if documented != expected or len(rows) != len(documented):
        raise SystemExit(
            "Update AGENTS.md with one row per component. Stage new files first.\n"
            f"Missing: {sorted(expected - documented)}\n"
            f"Stale: {sorted(documented - expected)}\n"
            f"Duplicates: {sorted({p for p in rows if rows.count(p) > 1})}"
        )
    print(f"AGENTS.md covers {len(rows)} components")


if __name__ == "__main__":
    main()
