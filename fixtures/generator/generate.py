#!/usr/bin/env python3
# SPDX-FileCopyrightText: The Foliolight Contributors
# SPDX-License-Identifier: Apache-2.0
"""Generate or verify Foliolight's deterministic synthetic fixture corpus.

Usage:
  python3 fixtures/generator/generate.py [--out fixtures]
  python3 fixtures/generator/generate.py --check
  python3 fixtures/generator/generate.py --large /tmp/foliolight-large
  python3 fixtures/generator/generate.py --hostile /tmp/foliolight-hostile
  python3 fixtures/generator/generate.py --late-key /tmp/late-key-vdr.json
  python3 fixtures/generator/generate.py --apply-mtimes
"""

from __future__ import annotations

import argparse
import shutil
import sys
import tempfile
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent.parent
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

from fixtures.generator.formats import generate_format_fixtures, generate_late_key_file
from fixtures.generator.large import generate_large_files
from fixtures.generator.library import apply_mtimes_manifest, generate_library
from fixtures.generator.malicious import generate_on_demand_hostile, generate_static_malicious
from fixtures.generator.tools import generate_tool_fixtures
from fixtures.generator.workbook import generate_workbook

STRUCTURE_DIR = REPO_ROOT / "packs" / "bundled" / "fedramp-json" / "structure"
DEFAULT_OUT = REPO_ROOT / "fixtures"

MANAGED_SUBDIRS = ("library", "formats", "malicious")
MANAGED_FILES = ("library-mtimes.json",)


def _clean_managed(out_dir: Path) -> None:
    for sub in MANAGED_SUBDIRS:
        p = out_dir / sub
        if p.exists():
            shutil.rmtree(p)
    for fname in MANAGED_FILES:
        p = out_dir / fname
        if p.exists():
            p.unlink()


def generate_committed(out_dir: Path) -> None:
    out_dir.mkdir(parents=True, exist_ok=True)
    _clean_managed(out_dir)
    generate_library(out_dir / "library", out_dir / "library-mtimes.json", STRUCTURE_DIR)
    generate_format_fixtures(out_dir / "formats", STRUCTURE_DIR)
    generate_tool_fixtures(out_dir / "formats")
    generate_workbook(out_dir / "formats")
    generate_static_malicious(out_dir / "malicious")


def _snapshot_managed(root: Path) -> dict[str, bytes]:
    snap: dict[str, bytes] = {}
    for fname in MANAGED_FILES:
        p = root / fname
        if p.is_file():
            snap[fname] = p.read_bytes()
    for sub in MANAGED_SUBDIRS:
        base = root / sub
        if not base.exists():
            continue
        for p in sorted(base.rglob("*")):
            if p.is_file():
                snap[p.relative_to(root).as_posix()] = p.read_bytes()
    return snap


def check_committed(committed_dir: Path) -> int:
    with tempfile.TemporaryDirectory(prefix="foliolight-fixtures-check-") as tmp:
        tmp_path = Path(tmp)
        generate_committed(tmp_path)
        expected = _snapshot_managed(tmp_path)
        actual = _snapshot_managed(committed_dir)

    diffs: list[str] = []
    for rel in sorted(set(expected) | set(actual)):
        if rel not in actual:
            diffs.append(f"missing in committed fixtures: {rel}")
        elif rel not in expected:
            diffs.append(f"unexpected extra file in committed fixtures: {rel}")
        elif expected[rel] != actual[rel]:
            diffs.append(f"bytes differ: {rel}")

    if diffs:
        for line in diffs[:50]:
            print(line, file=sys.stderr)
        if len(diffs) > 50:
            print(f"... and {len(diffs) - 50} more differences", file=sys.stderr)
        return 1
    print(f"check passed: {len(actual)} committed fixture files match generator output byte-for-byte.")
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--out",
        type=Path,
        default=None,
        help="Output directory for committed fixtures (default: fixtures/).",
    )
    parser.add_argument(
        "--large",
        type=Path,
        default=None,
        help="Generate large benchmark files (100/300/500/60 MB and 200k findings) into DIR.",
    )
    parser.add_argument(
        "--hostile",
        type=Path,
        default=None,
        help="Generate large and symlink hostile-input files into DIR.",
    )
    parser.add_argument(
        "--late-key",
        type=Path,
        default=None,
        help="Generate a >5 MB late-root-key VDR JSON document at FILE.",
    )
    parser.add_argument(
        "--check",
        action="store_true",
        help="Regenerate committed fixtures into a temp folder and compare byte-for-byte.",
    )
    parser.add_argument(
        "--apply-mtimes",
        action="store_true",
        help="Apply fixtures/library-mtimes.json timestamps to fixtures/library/.",
    )
    args = parser.parse_args(argv)

    on_demand = any((args.large, args.hostile, args.late_key, args.check, args.apply_mtimes))

    if args.check:
        target = args.out if args.out is not None else DEFAULT_OUT
        return check_committed(target)

    if args.apply_mtimes:
        base = args.out if args.out is not None else DEFAULT_OUT
        apply_mtimes_manifest(base / "library", base / "library-mtimes.json")
        print(f"applied mtimes from {base / 'library-mtimes.json'}")
        return 0

    if args.out is not None or not on_demand:
        target = args.out if args.out is not None else DEFAULT_OUT
        generate_committed(target)
        print(f"generated committed fixtures in {target}")

    if args.large is not None:
        generate_large_files(args.large)
        print(f"generated large benchmark fixtures in {args.large}")

    if args.hostile is not None:
        generate_on_demand_hostile(args.hostile)
        print(f"generated on-demand hostile fixtures in {args.hostile}")

    if args.late_key is not None:
        generate_late_key_file(args.late_key, STRUCTURE_DIR)
        print(f"generated late-root-key VDR fixture at {args.late_key}")

    return 0


if __name__ == "__main__":
    sys.exit(main())
