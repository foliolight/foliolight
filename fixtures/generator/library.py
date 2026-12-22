# SPDX-FileCopyrightText: The Foliolight Contributors
# SPDX-License-Identifier: Apache-2.0
"""Generate the committed synthetic sample library under fixtures/library/."""

from __future__ import annotations

import csv
import datetime as dt
import hashlib
import io
import json
import os
import random
from pathlib import Path
from typing import Any

from .common import (
    COMPONENTS,
    DETECTION_SOURCES,
    iso_to_unix,
    make_docx_bytes,
    make_pdf_bytes,
    make_png_bytes,
    make_rng,
)
from .formats import SUPPLEMENTARY_NOTES, build_cpo_body
from .oscal import (
    build_catalog,
    build_component_definition,
    build_poam,
    build_profile,
    build_sap,
    build_sar,
    build_ssp,
    catalog_to_xml,
    compdef_to_xml,
    poam_to_xml,
    profile_to_xml,
    sap_to_xml,
    sar_to_xml,
    ssp_to_xml,
    to_yaml,
)
from .schema_check import SchemaRegistry, validate_instance

VULN_DISPOSITIONS = ("open", "accepted", "false positive", "fixed")

CSV_HEADERS = [
    "Finding ID",
    "Disposition",
    "Internet Reachable",
    "Likely Exploitable",
    "Impact Rating",
    "Overdue",
    "Detection Source",
    "Detected Date",
    "Due Date",
    "Component",
    "Description",
    "Supplementary Risk Information",
]


def _dump_json(obj: Any) -> str:
    return json.dumps(obj, indent=2, ensure_ascii=False) + "\n"


def _write_text(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8", newline="\n")


def _write_bytes(path: Path, data: bytes) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data)


def generate_vuln_findings(
    rng: random.Random,
    count: int,
    prefix: str,
    period_end: dt.date,
    *,
    drop_due_date: bool = False,
    add_diff_fields: bool = False,
) -> list[dict[str, Any]]:
    """Generate deterministic synthetic vulnerability report findings."""
    owners = (
        "Platform Security Team",
        "Runtime Engineering",
        "Edge Networking",
        "Identity Operations",
    )
    vendors = (
        "Example Runtime Upstream",
        "Example Base OS",
        "Internal Package",
        "Example Proxy Suite",
    )

    findings: list[dict[str, Any]] = []
    for idx in range(count):
        # Spread across dispositions with realistic proportions.
        roll = rng.randrange(100)
        if roll < 42:
            disposition = "open"
        elif roll < 62:
            disposition = "accepted"
        elif roll < 77:
            disposition = "false positive"
        else:
            disposition = "fixed"

        detected = period_end - dt.timedelta(days=rng.randint(0, 89))
        due = detected + dt.timedelta(days=rng.choice((15, 30, 60, 90)))
        comp = COMPONENTS[rng.randrange(len(COMPONENTS))]
        src = DETECTION_SOURCES[rng.randrange(len(DETECTION_SOURCES))]

        item: dict[str, Any] = {
            "findingId": f"{prefix}-{idx + 1:05d}",
            "disposition": disposition,
            "detectionSource": src,
            "detectedDate": detected.isoformat(),
            "component": comp,
            "description": f"Synthetic {src.lower()} finding affecting {comp} build {(idx % 40) + 1}.",
        }

        # Leave a controlled fraction of optional/chart fields absent so "missing" counts are non-zero.
        if idx % 29 != 0:
            item["internetReachable"] = rng.random() < 0.38
        if idx % 31 != 0:
            item["likelyExploitable"] = rng.random() < 0.32
        if idx % 23 != 0:
            item["impactRating"] = rng.randint(0, 5)
        if idx % 19 != 0:
            item["overdue"] = (disposition == "open") and (rng.random() < 0.25)

        if not drop_due_date and (disposition in ("open", "accepted") or idx % 4 == 0):
            item["dueDate"] = due.isoformat()

        if idx % 4 == 0:
            item["supplementaryRiskInformation"] = SUPPLEMENTARY_NOTES[
                idx % len(SUPPLEMENTARY_NOTES)
            ]

        if add_diff_fields:
            item["remediationOwner"] = owners[idx % len(owners)]
            item["vendorDependency"] = vendors[idx % len(vendors)]

        findings.append(item)
    return findings


def _format_csv_date(iso_date: str | None, us_format: bool) -> str:
    if not iso_date:
        return ""
    if not us_format:
        return iso_date
    y, m, d = iso_date.split("-")
    return f"{m}/{d}/{y}"


def _format_csv_bool(value: Any) -> str:
    if value is True:
        return "Yes"
    if value is False:
        return "No"
    return ""


def findings_to_csv(
    findings: list[dict[str, Any]],
    *,
    delimiter: str = ",",
    title_lines: tuple[str, ...] = (),
    us_dates: bool = False,
) -> str:
    buf = io.StringIO()
    for line in title_lines:
        buf.write(line + "\n")
    writer = csv.writer(buf, delimiter=delimiter, lineterminator="\n")
    writer.writerow(CSV_HEADERS)
    for item in findings:
        rating = item.get("impactRating")
        writer.writerow(
            [
                item.get("findingId", ""),
                item.get("disposition", ""),
                _format_csv_bool(item.get("internetReachable")),
                _format_csv_bool(item.get("likelyExploitable")),
                "" if rating is None else str(rating),
                _format_csv_bool(item.get("overdue")),
                item.get("detectionSource", ""),
                _format_csv_date(item.get("detectedDate"), us_dates),
                _format_csv_date(item.get("dueDate"), us_dates),
                item.get("component", ""),
                item.get("description", ""),
                item.get("supplementaryRiskInformation", ""),
            ]
        )
    return buf.getvalue()


def _write_library_config(library_dir: Path) -> None:
    cfg = """# SPDX-FileCopyrightText: The Foliolight Contributors
# SPDX-License-Identifier: Apache-2.0
apiVersion: foliolight/library/v1
kind: Library
metadata:
  name: Foliolight Synthetic Sample Library
cspFolders:
  depth: 1
  exclude: ["_archive", "Templates"]
documentTypes:
  - type: SSP
    match:
      names: ["01 - System Security Plan", "SSP", "System Security Plan"]
  - type: SAP
    match:
      glob: ["Assessment/*/Plan", "SAP"]
  - type: SAR
    match:
      glob: ["Assessment/*/Results", "SAR"]
  - type: POAM
    match:
      regex: "^(poa&?m|poa and m|plan of action).*$"
  - type: VulnReports
    label: Vulnerability Reports
    match:
      names: ["VulnReports", "Vulnerability Reports"]
  - type: Other
    match:
      names: ["Other", "Misc", "Supporting"]
primaryFiles:
  include: ["*.json", "*.xml", "*.yaml", "*.yml", "*.csv"]
  exclude: ["*-schema.json"]
versioning:
  strategy: auto
  compare: date
  fallback: mtime
"""
    _write_text(library_dir / "foliolight-library.yaml", cfg)


def _generate_aster(
    library_dir: Path, structure_dir: Path, mtimes: dict[str, dict[str, Any]]
) -> None:
    csp = library_dir / "Aster Example Cloud"
    provider = "Aster Example Cloud"
    domain = "example.com"

    # SSP folder: two dated versions with controlled diffs + deliberately inverted mtimes,
    # plus one undated file, attachments, and SHA256SUMS.
    ssp_oct = build_ssp(
        provider, domain, "2026.10", "2026-10-15T14:00:00Z", "aster-ssp-oct", variant="current"
    )
    ssp_jul = build_ssp(
        provider, domain, "2026.07", "2026-07-10T09:30:00Z", "aster-ssp-jul", variant="older"
    )
    ssp_undated = build_ssp(
        provider, domain, "draft", None, "aster-ssp-undated", variant="older", include_back_matter=False
    )

    oct_path = csp / "SSP" / "ssp-2026-10.json"
    jul_path = csp / "SSP" / "ssp-2026-07.json"
    undated_path = csp / "SSP" / "ssp-undated.json"

    _write_text(oct_path, _dump_json(ssp_oct))
    _write_text(jul_path, _dump_json(ssp_jul))
    _write_text(undated_path, _dump_json(ssp_undated))

    # Misleading modified times (recorded in manifest and applied on disk).
    mtime_entries = [
        (
            "Aster Example Cloud/SSP/ssp-2026-10.json",
            "2026-08-01T12:00:00Z",
            "Older mtime than ssp-2026-07.json despite newer metadata/last-modified (2026-10-15).",
        ),
        (
            "Aster Example Cloud/SSP/ssp-2026-07.json",
            "2026-11-01T12:00:00Z",
            "Newer mtime than ssp-2026-10.json despite older metadata/last-modified (2026-07-10).",
        ),
        (
            "Aster Example Cloud/SSP/ssp-undated.json",
            "2026-06-01T12:00:00Z",
            "No in-document last-modified date and no filename date; ranked by mtime as estimated.",
        ),
    ]
    for rel, iso, reason in mtime_entries:
        unix = iso_to_unix(iso)
        mtimes[rel] = {"iso8601": iso, "unix": unix, "reason": reason}

    # Placeholders linked from SSP back-matter rlinks.
    _write_bytes(csp / "SSP" / "boundary-diagram.png", make_png_bytes(64, 48, (59, 130, 246)))
    _write_bytes(
        csp / "SSP" / "system-overview.pdf",
        make_pdf_bytes(
            "Aster Example Cloud - System Overview",
            "Synthetic PDF placeholder linked from OSCAL SSP back-matter.",
        ),
    )
    _write_bytes(
        csp / "SSP" / "control-appendix.docx",
        make_docx_bytes(
            "Aster Example Cloud - Control Appendix",
            "Synthetic DOCX placeholder linked from OSCAL SSP back-matter.",
        ),
    )

    # SHA256SUMS: one right, one wrong, one missing file.
    oct_sha = hashlib.sha256(oct_path.read_bytes()).hexdigest()
    jul_sha = hashlib.sha256(jul_path.read_bytes()).hexdigest()
    wrong_jul_sha = ("0" if jul_sha[0] != "0" else "f") + jul_sha[1:]
    missing_sha = hashlib.sha256(b"missing-aster-ssp-2026-04").hexdigest()
    sha_text = (
        f"{oct_sha}  ssp-2026-10.json\n"
        f"{wrong_jul_sha}  ssp-2026-07.json\n"
        f"{missing_sha}  ssp-2026-04-missing.json\n"
    )
    _write_text(csp / "SSP" / "SHA256SUMS", sha_text)

    # SAP, SAR, POAM
    _write_text(
        csp / "SAP" / "sap-2026-09.json",
        _dump_json(
            build_sap(provider, domain, "2026.09", "2026-09-20T11:00:00Z", "aster-sap", "../SSP/ssp-2026-10.json")
        ),
    )
    _write_text(
        csp / "SAR" / "sar-2026-10.json",
        _dump_json(
            build_sar(provider, domain, "2026.10", "2026-10-12T15:00:00Z", "aster-sar", "../SAP/sap-2026-09.json")
        ),
    )
    _write_text(
        csp / "POAM" / "poam-2026-10.json",
        _dump_json(
            build_poam(provider, domain, "2026.10", "2026-10-15T16:00:00Z", "aster-poam", "../SSP/ssp-2026-10.json")
        ),
    )

    # Other: OSCAL catalog, profile, component-definition + non-OSCAL program JSON artifact with $schema.
    _write_text(
        csp / "Other" / "catalog-baseline.json",
        _dump_json(build_catalog(provider, domain, "2026-01-15T08:00:00Z", "aster-cat")),
    )
    _write_text(
        csp / "Other" / "profile-moderate.json",
        _dump_json(build_profile(provider, domain, "2026-02-01T08:00:00Z", "aster-prof", "catalog-baseline.json")),
    )
    _write_text(
        csp / "Other" / "component-definition.json",
        _dump_json(build_component_definition(provider, domain, "2026-03-01T08:00:00Z", "aster-cd")),
    )

    registry = SchemaRegistry(structure_dir)
    cpo_schema = registry.by_slug["certification-package-overview"]
    cpo_doc = {
        "$schema": cpo_schema["$id"],
        **build_cpo_body(provider=provider, acronym="AEC", domain=domain),
    }
    errs = validate_instance(cpo_doc, cpo_schema, registry)
    if errs:
        raise AssertionError(f"Aster program-artifact-cpo.json failed validation: {errs}")
    _write_text(csp / "Other" / "program-artifact-cpo.json", _dump_json(cpo_doc))


def _generate_brightwater(library_dir: Path) -> None:
    csp = library_dir / "Brightwater Example Hosting"
    provider = "Brightwater Example Hosting"
    domain = "example.org"

    # Nonstandard SSP folder with filename-pattern versioning (ssp_v3.xml, ssp_v4.xml).
    ssp_v3 = build_ssp(
        provider,
        domain,
        "v3",
        "2026-07-15T10:00:00Z",
        "bw-ssp-v3",
        profile_href="../Other/profile-moderate.xml",
        variant="older",
        include_back_matter=False,
    )
    ssp_v4 = build_ssp(
        provider,
        domain,
        "v4",
        "2026-10-18T16:00:00Z",
        "bw-ssp-v4",
        profile_href="../Other/profile-moderate.xml",
        variant="current",
        include_back_matter=False,
    )
    _write_text(csp / "01 - System Security Plan" / "ssp_v3.xml", ssp_to_xml(ssp_v3))
    _write_text(csp / "01 - System Security Plan" / "ssp_v4.xml", ssp_to_xml(ssp_v4))

    # Nonstandard Assessment nested folders.
    sap = build_sap(
        provider,
        domain,
        "v1",
        "2026-02-10T09:00:00Z",
        "bw-sap",
        "../../../01 - System Security Plan/ssp_v4.xml",
    )
    sar = build_sar(
        provider,
        domain,
        "v1",
        "2026-03-22T17:00:00Z",
        "bw-sar",
        "../Plan/sap_v1.xml",
    )
    _write_text(csp / "Assessment" / "2026-Q1" / "Plan" / "sap_v1.xml", sap_to_xml(sap))
    _write_text(csp / "Assessment" / "2026-Q1" / "Results" / "sar_v1.xml", sar_to_xml(sar))

    # Nonstandard POA and M folder.
    poam = build_poam(
        provider,
        domain,
        "v1",
        "2026-10-19T12:00:00Z",
        "bw-poam",
        "../01 - System Security Plan/ssp_v4.xml",
    )
    _write_text(csp / "POA and M" / "poam_v1.xml", poam_to_xml(poam))

    # Unmapped folder: Misc 2.
    _write_text(
        csp / "Misc 2" / "notes.xml",
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        "<unmapped-notes>\n"
        "  <provider>Brightwater Example Hosting</provider>\n"
        "  <note>This folder intentionally does not match any mapping rule.</note>\n"
        "</unmapped-notes>\n",
    )
    _write_text(
        csp / "Misc 2" / "inventory-summary.json",
        _dump_json(
            {
                "provider": provider,
                "folderStatus": "unmapped",
                "hostCount": 14,
                "region": "example-east-1",
            }
        ),
    )

    # Other OSCAL XML model families.
    _write_text(
        csp / "Other" / "catalog-baseline.xml",
        catalog_to_xml(build_catalog(provider, domain, "2026-01-15T08:00:00Z", "bw-cat")),
    )
    _write_text(
        csp / "Other" / "profile-moderate.xml",
        profile_to_xml(
            build_profile(provider, domain, "2026-02-01T08:00:00Z", "bw-prof", "catalog-baseline.xml")
        ),
    )
    _write_text(
        csp / "Other" / "component-definition.xml",
        compdef_to_xml(build_component_definition(provider, domain, "2026-03-01T08:00:00Z", "bw-cd")),
    )

    # Semicolon-delimited CSV vulnerability report with two title lines, MM/DD/YYYY dates, Yes/No flags.
    bw_rng = make_rng("brightwater-csv-2026-10")
    bw_findings = generate_vuln_findings(
        bw_rng, 250, "BW-2026-10", dt.date(2026, 10, 31)
    )
    bw_csv = findings_to_csv(
        bw_findings,
        delimiter=";",
        title_lines=(
            "Brightwater Example Hosting - Monthly Vulnerability Report",
            "Report Period: 10/01/2026 to 10/31/2026",
        ),
        us_dates=True,
    )
    _write_text(csp / "VulnReports" / "brightwater-vuln-report-2026-10.csv", bw_csv)


def _generate_cobalt(library_dir: Path, mtimes: dict[str, dict[str, Any]]) -> None:
    csp = library_dir / "Cobalt Example Systems"
    provider = "Cobalt Example Systems"
    domain = "example.net"

    # OSCAL YAML core documents.
    ssp = build_ssp(
        provider,
        domain,
        "2026.10",
        "2026-10-14T13:00:00Z",
        "cobalt-ssp",
        profile_href="../Other/profile-moderate.yaml",
        variant="current",
        include_back_matter=False,
    )
    sap = build_sap(
        provider, domain, "2026.09", "2026-09-10T10:00:00Z", "cobalt-sap", "../SSP/ssp-2026-10.yaml"
    )
    sar = build_sar(
        provider, domain, "2026.10", "2026-10-10T10:00:00Z", "cobalt-sar", "../SAP/sap-2026-09.yaml"
    )
    _write_text(csp / "SSP" / "ssp-2026-10.yaml", to_yaml(ssp) + "\n")
    _write_text(csp / "SAP" / "sap-2026-09.yaml", to_yaml(sap) + "\n")
    _write_text(csp / "SAR" / "sar-2026-10.yaml", to_yaml(sar) + "\n")

    # Three POA&M versions for comment drift + one undated working copy ("estimated" ordering).
    poam_v1 = build_poam(
        provider, domain, "v1", "2026-07-05T09:00:00Z", "cobalt-poam", "../SSP/ssp-2026-10.yaml",
        drift_stage=0, regenerate_uuids=False,
    )
    poam_v2 = build_poam(
        provider, domain, "v2", "2026-08-05T09:00:00Z", "cobalt-poam", "../SSP/ssp-2026-10.yaml",
        drift_stage=1, regenerate_uuids=False,
    )
    poam_v3 = build_poam(
        provider, domain, "v3", "2026-09-05T09:00:00Z", "cobalt-poam", "../SSP/ssp-2026-10.yaml",
        drift_stage=1, regenerate_uuids=True,
    )
    poam_est = build_poam(
        provider, domain, "working", None, "cobalt-poam-est", "../SSP/ssp-2026-10.yaml",
        drift_stage=0, regenerate_uuids=False,
    )
    _write_text(csp / "POAM" / "poam-v1-2026-07.yaml", to_yaml(poam_v1) + "\n")
    _write_text(csp / "POAM" / "poam-v2-2026-08.yaml", to_yaml(poam_v2) + "\n")
    _write_text(csp / "POAM" / "poam-v3-2026-09.yaml", to_yaml(poam_v3) + "\n")
    _write_text(csp / "POAM" / "poam-working-copy.yaml", to_yaml(poam_est) + "\n")

    mtimes["Cobalt Example Systems/POAM/poam-working-copy.yaml"] = {
        "iso8601": "2026-06-15T12:00:00Z",
        "unix": iso_to_unix("2026-06-15T12:00:00Z"),
        "reason": "No in-document last-modified date or filename date; exercises estimated ordering.",
    }

    # Shared OSCAL YAML models under Other/.
    _write_text(
        csp / "Other" / "catalog-baseline.yaml",
        to_yaml(build_catalog(provider, domain, "2026-01-15T08:00:00Z", "cobalt-cat")) + "\n",
    )
    _write_text(
        csp / "Other" / "profile-moderate.yaml",
        to_yaml(
            build_profile(provider, domain, "2026-02-01T08:00:00Z", "cobalt-prof", "catalog-baseline.yaml")
        )
        + "\n",
    )
    _write_text(
        csp / "Other" / "component-definition.yaml",
        to_yaml(build_component_definition(provider, domain, "2026-03-01T08:00:00Z", "cobalt-cd")) + "\n",
    )

    # Deep nesting (6 levels below CSP folder) and 2,000 tiny mixed-type files across 20 monthly folders.
    # Path: Other (1) / evidence (2) / YYYY (3) / Qn (4) / YYYY-MM (5) / artifacts (6) / <file>
    tiny_png = make_png_bytes(4, 4, (14, 165, 233))
    months = [
        (2025, m) for m in range(1, 13)
    ] + [
        (2026, m) for m in range(1, 9)
    ]  # 20 months x 100 files = 2,000 tiny files.
    for year, month in months:
        quarter = f"Q{((month - 1) // 3) + 1}"
        ym = f"{year:04d}-{month:02d}"
        leaf = csp / "Other" / "evidence" / str(year) / quarter / ym / "artifacts"
        leaf.mkdir(parents=True, exist_ok=True)
        for seq in range(1, 101):
            kind = seq % 5
            if kind == 1:
                (leaf / f"check-{seq:03d}.json").write_text(
                    f'{{"month":"{ym}","seq":{seq},"status":"ok"}}\n', encoding="utf-8"
                )
            elif kind == 2:
                (leaf / f"check-{seq:03d}.xml").write_text(
                    f'<check month="{ym}" seq="{seq}" status="ok"/>\n', encoding="utf-8"
                )
            elif kind == 3:
                (leaf / f"check-{seq:03d}.csv").write_text(
                    f"month,seq,status\n{ym},{seq},ok\n", encoding="utf-8"
                )
            elif kind == 4:
                (leaf / f"check-{seq:03d}.yaml").write_text(
                    f"month: \"{ym}\"\nseq: {seq}\nstatus: ok\n", encoding="utf-8"
                )
            else:
                (leaf / f"badge-{seq:03d}.png").write_bytes(tiny_png)

    # VulnReports: 3 monthly reports (~1,000 findings each), CSV twin of 2026-09,
    # 4th report with 2 new fields + 1 dropped field, misfiled SSP, and truncated report.
    vuln_dir = csp / "VulnReports"
    monthly_specs = [
        ("2026-07", dt.date(2026, 7, 1), dt.date(2026, 7, 31)),
        ("2026-08", dt.date(2026, 8, 1), dt.date(2026, 8, 31)),
        ("2026-09", dt.date(2026, 9, 1), dt.date(2026, 9, 30)),
    ]
    sept_findings: list[dict[str, Any]] = []
    for ym, start_d, end_d in monthly_specs:
        rng = make_rng(f"cobalt-vuln-{ym}")
        findings = generate_vuln_findings(rng, 1000, f"COB-{ym}", end_d)
        if ym == "2026-09":
            sept_findings = findings
        report = {
            "reportId": f"COB-VR-{ym}",
            "provider": provider,
            "reportDate": f"{end_d.isoformat()}T23:00:00Z",
            "reportPeriod": {"from": start_d.isoformat(), "to": end_d.isoformat()},
            "findings": findings,
        }
        _write_text(vuln_dir / f"vuln-report-{ym}.json", _dump_json(report))

    # CSV twin of vuln-report-2026-09.json (exact same 1,000 findings).
    _write_text(
        vuln_dir / "vuln-report-2026-09.csv",
        findings_to_csv(sept_findings, delimiter=",", title_lines=(), us_dates=False),
    )

    # Fourth monthly report: adds 2 new fields (remediationOwner, vendorDependency) and drops 1 (dueDate).
    oct_rng = make_rng("cobalt-vuln-2026-10")
    oct_findings = generate_vuln_findings(
        oct_rng, 1000, "COB-2026-10", dt.date(2026, 10, 31),
        drop_due_date=True, add_diff_fields=True,
    )
    oct_report = {
        "reportId": "COB-VR-2026-10",
        "provider": provider,
        "reportDate": "2026-10-31T23:00:00Z",
        "reportPeriod": {"from": "2026-10-01", "to": "2026-10-31"},
        "findings": oct_findings,
    }
    _write_text(vuln_dir / "vuln-report-2026-10-diff.json", _dump_json(oct_report))

    # Misfiled SSP sitting inside VulnReports ("does not fit").
    misfiled = build_ssp(
        provider,
        domain,
        "2026.10-misfiled",
        "2026-10-15T10:00:00Z",
        "cobalt-misfiled-ssp",
        profile_href="../Other/profile-moderate.yaml",
        variant="current",
        include_back_matter=False,
    )
    _write_text(vuln_dir / "misfiled-ssp-2026-10.json", _dump_json(misfiled))

    # Truncated report ending mid-record ("cannot read").
    trunc_rng = make_rng("cobalt-vuln-2026-11-trunc")
    trunc_findings = generate_vuln_findings(trunc_rng, 120, "COB-2026-11", dt.date(2026, 11, 30))
    trunc_full = _dump_json(
        {
            "reportId": "COB-VR-2026-11",
            "provider": provider,
            "reportDate": "2026-11-30T23:00:00Z",
            "reportPeriod": {"from": "2026-11-01", "to": "2026-11-30"},
            "findings": trunc_findings,
        }
    )
    cut_at = int(len(trunc_full) * 0.91)
    _write_text(vuln_dir / "vuln-report-2026-11-truncated.json", trunc_full[:cut_at])


def apply_mtimes_manifest(library_dir: Path, manifest_path: Path) -> None:
    """Apply intended modified times from fixtures/library-mtimes.json."""
    data = json.loads(manifest_path.read_text(encoding="utf-8"))
    for rel, info in data["files"].items():
        target = library_dir / rel
        if target.exists():
            ts = int(info["unix"])
            os.utime(target, (ts, ts))


def generate_library(library_dir: Path, manifest_path: Path, structure_dir: Path) -> None:
    """Generate fixtures/library/ and fixtures/library-mtimes.json."""
    library_dir.mkdir(parents=True, exist_ok=True)
    mtimes: dict[str, dict[str, Any]] = {}

    _write_library_config(library_dir)
    _generate_aster(library_dir, structure_dir, mtimes)
    _generate_brightwater(library_dir)
    _generate_cobalt(library_dir, mtimes)

    manifest = {
        "description": "Intended modification timestamps (UTC) for fixtures whose tests depend on file mtime.",
        "files": dict(sorted(mtimes.items())),
    }
    manifest_path.write_text(_dump_json(manifest), encoding="utf-8", newline="\n")
    apply_mtimes_manifest(library_dir, manifest_path)
