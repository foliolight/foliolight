#!/usr/bin/env python3
# SPDX-FileCopyrightText: The Foliolight Contributors
# SPDX-License-Identifier: Apache-2.0
"""Independent expected-count calculator for vulnerability reports and format fixtures.

Shares zero code with the fixture generator: reads generated files from disk
using only the Python standard library and writes fixtures/expected/*.json.

Usage:
  python3 fixtures/generator/count.py [--fixtures fixtures]
  python3 fixtures/generator/count.py --check [--fixtures fixtures]
"""

from __future__ import annotations

import argparse
import csv
import datetime as dt
import json
import sys
from collections import Counter
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parent.parent.parent


def _tally_field(values: list[str | None]) -> dict[str, Any]:
    counts: Counter[str] = Counter()
    missing = 0
    for val in values:
        if val is None or val == "":
            missing += 1
        else:
            counts[val] += 1
    return {
        "present": len(values) - missing,
        "missing": missing,
        "byValue": {k: counts[k] for k in sorted(counts)},
    }


def _exposure_class(irv: bool | None, lev: bool | None) -> str | None:
    if irv is None or lev is None:
        return None
    left = "IRV" if irv else "NIRV"
    right = "LEV" if lev else "NLEV"
    return f"{left}+{right}"


def _bool_str(val: bool | None) -> str | None:
    if val is True:
        return "true"
    if val is False:
        return "false"
    return None


def _month_from_iso(text: str | None) -> str | None:
    if not text or len(text) < 7:
        return None
    return text[:7]


def _parse_csv_bool(text: str) -> bool | None:
    cleaned = text.strip().lower()
    if not cleaned:
        return None
    if cleaned in ("yes", "y", "true", "1"):
        return True
    if cleaned in ("no", "n", "false", "0"):
        return False
    raise ValueError(f"unexpected CSV boolean value: {text!r}")


def _parse_csv_month(text: str) -> str | None:
    cleaned = text.strip()
    if not cleaned:
        return None
    for fmt in ("%Y-%m-%d", "%m/%d/%Y"):
        try:
            d = dt.datetime.strptime(cleaned, fmt).date()
            return f"{d.year:04d}-{d.month:02d}"
        except ValueError:
            continue
    raise ValueError(f"unexpected CSV date value: {text!r}")


def count_cobalt_json(path: Path, rel_source: str) -> dict[str, Any]:
    doc = json.loads(path.read_text(encoding="utf-8"))
    rows = doc["findings"]
    irvs = [r.get("internetReachable") if isinstance(r.get("internetReachable"), bool) else None for r in rows]
    levs = [r.get("likelyExploitable") if isinstance(r.get("likelyExploitable"), bool) else None for r in rows]
    ods = [r.get("overdue") if isinstance(r.get("overdue"), bool) else None for r in rows]

    fields = {
        "disposition": _tally_field([r.get("disposition") for r in rows]),
        "internetReachable": _tally_field([_bool_str(v) for v in irvs]),
        "likelyExploitable": _tally_field([_bool_str(v) for v in levs]),
        "exposureClass": _tally_field([_exposure_class(a, b) for a, b in zip(irvs, levs)]),
        "impactRating": _tally_field(
            [str(r["impactRating"]) if "impactRating" in r and r["impactRating"] is not None else None for r in rows]
        ),
        "overdue": _tally_field([_bool_str(v) for v in ods]),
        "detectionSource": _tally_field([r.get("detectionSource") for r in rows]),
        "detectedMonth": _tally_field([_month_from_iso(r.get("detectedDate")) for r in rows]),
        "dueMonth": _tally_field([_month_from_iso(r.get("dueDate")) for r in rows]),
        "supplementaryRiskInformation": _tally_field(
            ["present" if r.get("supplementaryRiskInformation") else None for r in rows]
        ),
    }
    return {
        "source": rel_source,
        "format": "synthetic-vuln-report-json",
        "totalRecords": len(rows),
        "fields": fields,
    }


def count_vuln_csv(
    path: Path,
    rel_source: str,
    *,
    delimiter: str,
    skip_title_lines: int,
) -> dict[str, Any]:
    lines = path.read_text(encoding="utf-8").splitlines()
    reader = csv.DictReader(lines[skip_title_lines:], delimiter=delimiter)
    rows = list(reader)

    irvs = [_parse_csv_bool(r.get("Internet Reachable", "")) for r in rows]
    levs = [_parse_csv_bool(r.get("Likely Exploitable", "")) for r in rows]
    ods = [_parse_csv_bool(r.get("Overdue", "")) for r in rows]

    fields = {
        "disposition": _tally_field([r.get("Disposition", "").strip() or None for r in rows]),
        "internetReachable": _tally_field([_bool_str(v) for v in irvs]),
        "likelyExploitable": _tally_field([_bool_str(v) for v in levs]),
        "exposureClass": _tally_field([_exposure_class(a, b) for a, b in zip(irvs, levs)]),
        "impactRating": _tally_field([r.get("Impact Rating", "").strip() or None for r in rows]),
        "overdue": _tally_field([_bool_str(v) for v in ods]),
        "detectionSource": _tally_field([r.get("Detection Source", "").strip() or None for r in rows]),
        "detectedMonth": _tally_field([_parse_csv_month(r.get("Detected Date", "")) for r in rows]),
        "dueMonth": _tally_field([_parse_csv_month(r.get("Due Date", "")) for r in rows]),
        "supplementaryRiskInformation": _tally_field(
            ["present" if r.get("Supplementary Risk Information", "").strip() else None for r in rows]
        ),
    }
    return {
        "source": rel_source,
        "format": "synthetic-vuln-report-csv",
        "totalRecords": len(rows),
        "fields": fields,
    }


def _count_fedramp_vuln_details(details: list[dict[str, Any]]) -> dict[str, Any]:
    irvs = [d.get("isInternetReachable") if isinstance(d.get("isInternetReachable"), bool) else None for d in details]
    levs = [d.get("isLikelyExploitable") if isinstance(d.get("isLikelyExploitable"), bool) else None for d in details]
    ods = [
        d["overdueStatus"]["isOverdue"]
        if isinstance(d.get("overdueStatus"), dict)
        and isinstance(d["overdueStatus"].get("isOverdue"), bool)
        else None
        for d in details
    ]
    return {
        "currentRating": _tally_field(
            [
                str(d["currentRating"])
                if "currentRating" in d and d["currentRating"] is not None
                else None
                for d in details
            ]
        ),
        "isInternetReachable": _tally_field([_bool_str(v) for v in irvs]),
        "isLikelyExploitable": _tally_field([_bool_str(v) for v in levs]),
        "exposureClass": _tally_field([_exposure_class(a, b) for a, b in zip(irvs, levs)]),
        "overdue": _tally_field([_bool_str(v) for v in ods]),
        "finalDisposition": _tally_field([d.get("finalDisposition") for d in details]),
        "detectionSource": _tally_field(
            [d.get("detection", {}).get("detectionSource") for d in details]
        ),
        "detectedMonth": _tally_field(
            [_month_from_iso(d.get("detection", {}).get("detectedAt")) for d in details]
        ),
        "evaluationCompletedAt": _tally_field(
            ["present" if d.get("evaluationCompletedAt") else None for d in details]
        ),
        "projectedNextReduction": _tally_field(
            ["present" if d.get("projectedNextReduction") else None for d in details]
        ),
        "supplementaryRiskInformation": _tally_field(
            ["present" if d.get("supplementaryRiskInformation") else None for d in details]
        ),
    }


def count_fedramp_vdr(path: Path, rel_source: str) -> dict[str, Any]:
    doc = json.loads(path.read_text(encoding="utf-8"))
    details = doc["vulnerabilities"]
    return {
        "source": rel_source,
        "format": "vulnerability-detail-report",
        "totalRecords": len(details),
        "fields": _count_fedramp_vuln_details(details),
    }


def count_fedramp_avi(path: Path, rel_source: str) -> dict[str, Any]:
    doc = json.loads(path.read_text(encoding="utf-8"))
    details = [item["vulnerabilityDetail"] for item in doc["acceptedVulnerabilities"]]
    return {
        "source": rel_source,
        "format": "accepted-vulnerability-info",
        "totalRecords": len(details),
        "fields": _count_fedramp_vuln_details(details),
    }


def count_fedramp_hva(path: Path, rel_source: str) -> dict[str, Any]:
    doc = json.loads(path.read_text(encoding="utf-8"))
    active = doc["activeVulnerabilities"]
    accepted = [item["vulnerabilityDetail"] for item in doc["acceptedVulnerabilities"]]
    combined = active + accepted
    return {
        "source": rel_source,
        "format": "historical-ver-activity",
        "totalActiveRecords": len(active),
        "totalAcceptedRecords": len(accepted),
        "totalRecords": len(combined),
        "activeFields": _count_fedramp_vuln_details(active),
        "acceptedFields": _count_fedramp_vuln_details(accepted),
        "fields": _count_fedramp_vuln_details(combined),
    }


def count_fedramp_sdr(path: Path, rel_source: str) -> dict[str, Any]:
    doc = json.loads(path.read_text(encoding="utf-8"))
    reqs = doc["fedRampRequirements"]
    controls = doc.get("securityControls", [])
    families = [r["frrID"].split("-", 1)[0] if "-" in r.get("frrID", "") else None for r in reqs]
    return {
        "source": rel_source,
        "format": "security-decision-record",
        "totalRequirements": len(reqs),
        "totalSecurityControls": len(controls),
        "fields": {
            "frrImplementationStatus": _tally_field([r.get("frrImplementationStatus") for r in reqs]),
            "frrIdFamily": _tally_field(families),
            "controlImplementationStatus": _tally_field(
                [c.get("controlImplementationStatus") for c in controls]
            ),
        },
    }


def _one_of(record: dict[str, Any], *keys: str) -> str | None:
    """Every value under these keys of a component's licenses, joined."""
    found: list[str] = []
    for each in record.get("licenses", []):
        for value in (each.get("license", {}).get(k) if k != "expression" else each.get(k) for k in keys):
            if value and value not in found:
                found.append(value)
    return ", ".join(found) or None


def _group(records: list[dict[str, Any]], **fields: Any) -> dict[str, Any]:
    tallies = {name: _tally_field([read(r) for r in records]) for name, read in fields.items()}
    return {"total": len(records), "fields": tallies}


def count_sarif(path: Path, rel: str) -> dict[str, Any]:
    data = json.loads(path.read_text(encoding="utf-8"))
    results = [r for run in data["runs"] for r in run.get("results", [])]
    return {
        "source": rel,
        "results": _group(
            results,
            level=lambda r: r.get("level"),
            rule=lambda r: r.get("ruleId"),
            baseline=lambda r: r.get("baselineState"),
            file=lambda r: r["locations"][0]["physicalLocation"]["artifactLocation"]["uri"],
        ),
        "tiles": {
            "Results": len(results),
            "Errors": sum(r.get("level") == "error" for r in results),
            "Suppressed": sum(bool(r.get("suppressions")) for r in results),
        },
    }


def count_cyclonedx(path: Path, rel: str) -> dict[str, Any]:
    data = json.loads(path.read_text(encoding="utf-8"))
    parts = data["components"]
    found = data["vulnerabilities"]
    return {
        "source": rel,
        "components": _group(
            parts,
            type=lambda c: c.get("type"),
            scope=lambda c: c.get("scope"),
            license=lambda c: _one_of(c, "id"),
        ),
        "vulnerabilities": _group(
            found,
            severity=lambda v: v["ratings"][0]["severity"],
            state=lambda v: v["analysis"]["state"],
        ),
        "tiles": {
            "Components": len(parts),
            "No license stated": sum(_one_of(c, "id", "name", "expression") is None for c in parts),
            "Vulnerabilities": len(found),
        },
    }


def count_spdx(path: Path, rel: str) -> dict[str, Any]:
    data = json.loads(path.read_text(encoding="utf-8"))
    packages = data["packages"]
    links = data["relationships"]
    return {
        "source": rel,
        "packages": _group(
            packages,
            purpose=lambda p: p.get("primaryPackagePurpose"),
            concluded=lambda p: p.get("licenseConcluded"),
            supplier=lambda p: p.get("supplier"),
        ),
        "relationships": _group(links, type=lambda r: r.get("relationshipType")),
        "tiles": {
            "Packages": len(packages),
            "No license concluded": sum(p.get("licenseConcluded") in (None, "NOASSERTION") for p in packages),
            "Relationships": len(links),
        },
    }


def count_change_list(path: Path, rel: str) -> dict[str, Any]:
    changes = json.loads(path.read_text(encoding="utf-8"))["notifications"]
    return {
        "source": rel,
        "changes": _group(
            changes,
            type=lambda c: c.get("changeType"),
            start=lambda c: _month_from_iso(c["planAndTimeline"].get("plannedStart")),
        ),
        "tiles": {"Notifications": len(changes)},
    }


def compute_all_expected(fixtures_dir: Path) -> dict[str, str]:
    lib = fixtures_dir / "library"
    fmt = fixtures_dir / "formats"

    cobalt_vulns = lib / "Cobalt Example Systems" / "VulnReports"
    bw_vulns = lib / "Brightwater Example Hosting" / "VulnReports"

    outputs: dict[str, dict[str, Any]] = {
        "cobalt-vuln-2026-07.json": count_cobalt_json(
            cobalt_vulns / "vuln-report-2026-07.json",
            "library/Cobalt Example Systems/VulnReports/vuln-report-2026-07.json",
        ),
        "cobalt-vuln-2026-08.json": count_cobalt_json(
            cobalt_vulns / "vuln-report-2026-08.json",
            "library/Cobalt Example Systems/VulnReports/vuln-report-2026-08.json",
        ),
        "cobalt-vuln-2026-09.json": count_cobalt_json(
            cobalt_vulns / "vuln-report-2026-09.json",
            "library/Cobalt Example Systems/VulnReports/vuln-report-2026-09.json",
        ),
        "cobalt-vuln-2026-09-csv.json": count_vuln_csv(
            cobalt_vulns / "vuln-report-2026-09.csv",
            "library/Cobalt Example Systems/VulnReports/vuln-report-2026-09.csv",
            delimiter=",",
            skip_title_lines=0,
        ),
        "cobalt-vuln-2026-10-diff.json": count_cobalt_json(
            cobalt_vulns / "vuln-report-2026-10-diff.json",
            "library/Cobalt Example Systems/VulnReports/vuln-report-2026-10-diff.json",
        ),
        "brightwater-vuln-2026-10-csv.json": count_vuln_csv(
            bw_vulns / "brightwater-vuln-report-2026-10.csv",
            "library/Brightwater Example Hosting/VulnReports/brightwater-vuln-report-2026-10.csv",
            delimiter=";",
            skip_title_lines=2,
        ),
        "format-vulnerability-detail-report.json": count_fedramp_vdr(
            fmt / "vulnerability-detail-report" / "valid.json",
            "formats/vulnerability-detail-report/valid.json",
        ),
        "format-accepted-vulnerability-info.json": count_fedramp_avi(
            fmt / "accepted-vulnerability-info" / "valid.json",
            "formats/accepted-vulnerability-info/valid.json",
        ),
        "format-historical-ver-activity.json": count_fedramp_hva(
            fmt / "historical-ver-activity" / "valid.json",
            "formats/historical-ver-activity/valid.json",
        ),
        "format-security-decision-record.json": count_fedramp_sdr(
            fmt / "security-decision-record" / "valid.json",
            "formats/security-decision-record/valid.json",
        ),
        "format-sarif.json": count_sarif(fmt / "sarif" / "valid.sarif", "formats/sarif/valid.sarif"),
        "format-cyclonedx.json": count_cyclonedx(
            fmt / "cyclonedx" / "valid.json", "formats/cyclonedx/valid.json"
        ),
        "format-spdx.json": count_spdx(fmt / "spdx" / "valid.json", "formats/spdx/valid.json"),
        "format-significant-change-list.json": count_change_list(
            fmt / "significant-change-list" / "valid.json", "formats/significant-change-list/valid.json"
        ),
    }

    # Verify the JSON report and its CSV twin produce identical counts across every chart field.
    json_twin = outputs["cobalt-vuln-2026-09.json"]
    csv_twin = outputs["cobalt-vuln-2026-09-csv.json"]
    if json_twin["totalRecords"] != csv_twin["totalRecords"] or json_twin["fields"] != csv_twin["fields"]:
        raise AssertionError("Cobalt 2026-09 JSON and CSV twin counts differ!")

    return {
        name: json.dumps(payload, indent=2, ensure_ascii=False) + "\n"
        for name, payload in sorted(outputs.items())
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--fixtures",
        type=Path,
        default=REPO_ROOT / "fixtures",
        help="Fixtures root directory (default: fixtures/).",
    )
    parser.add_argument(
        "--check",
        action="store_true",
        help="Compare computed expected counts against committed fixtures/expected/*.json.",
    )
    args = parser.parse_args(argv)

    computed = compute_all_expected(args.fixtures)
    expected_dir = args.fixtures / "expected"

    if args.check:
        if not expected_dir.is_dir():
            print(f"missing directory: {expected_dir}", file=sys.stderr)
            return 1
        actual = {p.name: p.read_text(encoding="utf-8") for p in sorted(expected_dir.glob("*.json"))}
        diffs: list[str] = []
        for name in sorted(set(computed) | set(actual)):
            if name not in actual:
                diffs.append(f"missing expected file: expected/{name}")
            elif name not in computed:
                diffs.append(f"unexpected extra file: expected/{name}")
            elif computed[name] != actual[name]:
                diffs.append(f"counts differ: expected/{name}")
        if diffs:
            for d in diffs:
                print(d, file=sys.stderr)
            return 1
        print(f"count check passed: {len(computed)} expected count files match.")
        return 0

    expected_dir.mkdir(parents=True, exist_ok=True)
    for existing in expected_dir.glob("*.json"):
        if existing.name not in computed:
            existing.unlink()
    for name, text in computed.items():
        (expected_dir / name).write_text(text, encoding="utf-8", newline="\n")
    print(f"wrote {len(computed)} expected count files to {expected_dir}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
