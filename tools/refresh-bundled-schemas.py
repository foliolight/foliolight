#!/usr/bin/env python3
# SPDX-FileCopyrightText: The Foliolight Contributors
# SPDX-License-Identifier: Apache-2.0
"""Copy the published schemas into the bundled pack, or verify the copies.

Development only. The app never runs this and never downloads schemas.

  tools/refresh-bundled-schemas.py --verify
      Offline. Check every bundled copy against PROVENANCE.yaml.
  tools/refresh-bundled-schemas.py --commit <full sha> --date <YYYY-MM-DD>
      Download the files at that commit and rewrite PROVENANCE.yaml.
"""

import argparse
import hashlib
import json
import re
import sys
import urllib.request
from pathlib import Path

PACK = Path(__file__).resolve().parent.parent / "packs" / "bundled" / "fedramp-json"
STRUCTURE = PACK / "structure"
PROVENANCE = PACK / "PROVENANCE.yaml"
REPOSITORY = "https://github.com/FedRAMP/schemas"
RAW = "https://raw.githubusercontent.com/FedRAMP/schemas"
SITE = "https://www.fedramp.gov/schemas"
SCHEMA_DATE = "2026-06-24"
NAMES = [
    "accepted-vulnerability-info",
    "advisor-information",
    "assessor-information",
    "certification-package-overview",
    "common-definitions",
    "historical-ver-activity",
    "incident-report",
    "ongoing-certification-report",
    "security-decision-record",
    "significant-change-notifications",
    "vulnerability-detail-report",
]


def file_name(name: str) -> str:
    return f"fedramp-{name}-schema-{SCHEMA_DATE}.json"


def quoted(value: str) -> str:
    # A JSON string is also a valid YAML double-quoted string.
    return json.dumps(value, ensure_ascii=False)


def refresh(commit: str, date: str) -> None:
    STRUCTURE.mkdir(parents=True, exist_ok=True)
    # The header below belongs to the file being written, not to this script.
    # REUSE-IgnoreStart
    lines = [
        "# SPDX-FileCopyrightText: The Foliolight Contributors",
        "# SPDX-License-Identifier: Apache-2.0",
        # REUSE-IgnoreEnd
        "# Written by tools/refresh-bundled-schemas.py. Do not edit by hand.",
        "files:",
    ]
    for name in NAMES:
        target = file_name(name)
        source = f"{RAW}/{commit}/{target}"
        with urllib.request.urlopen(source, timeout=30) as response:
            data = response.read()
        schema = json.loads(data)
        (STRUCTURE / target).write_bytes(data)
        lines += [
            f"  - file: {quoted('structure/' + target)}",
            f"    title: {quoted(schema['title'])}",
            f"    pulledFrom: {quoted(REPOSITORY)}",
            f"    gitCommit: {quoted(commit)}",
            f"    sourceUrl: {quoted(source)}",
            f"    alsoPublishedAt: {quoted(f'{SITE}/{target}')}",
            f"    id: {quoted(schema['$id'])}",
            f"    retrievedOn: {quoted(date)}",
            f"    sha256: {quoted(hashlib.sha256(data).hexdigest())}",
        ]
    PROVENANCE.write_text("\n".join(lines) + "\n", encoding="utf-8")


def verify() -> int:
    text = PROVENANCE.read_text(encoding="utf-8")
    recorded = dict(
        re.findall(r'- file: "([^"]+)".*?sha256: "([0-9a-f]{64})"', text, re.DOTALL)
    )
    present = {f"structure/{p.name}" for p in STRUCTURE.iterdir() if p.is_file()}
    problems = [f"not recorded: {p}" for p in sorted(present - set(recorded))]
    for path, expected in sorted(recorded.items()):
        if path not in present:
            problems.append(f"missing: {path}")
        elif hashlib.sha256((PACK / path).read_bytes()).hexdigest() != expected:
            problems.append(f"hash differs: {path}")
    if len(recorded) != len(NAMES):
        problems.append(f"expected {len(NAMES)} records, found {len(recorded)}")
    for problem in problems:
        print(problem, file=sys.stderr)
    if not problems:
        print(f"provenance: {len(recorded)} files match")
    return 1 if problems else 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--verify", action="store_true")
    parser.add_argument("--commit")
    parser.add_argument("--date")
    args = parser.parse_args()
    if not args.verify:
        if not re.fullmatch(r"[0-9a-f]{40}", args.commit or ""):
            parser.error("--commit needs a full 40-character SHA")
        if not re.fullmatch(r"\d{4}-\d{2}-\d{2}", args.date or ""):
            parser.error("--date needs YYYY-MM-DD")
        refresh(args.commit, args.date)
    return verify()


if __name__ == "__main__":
    sys.exit(main())
