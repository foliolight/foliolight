# SPDX-FileCopyrightText: The Foliolight Contributors
# SPDX-License-Identifier: Apache-2.0
"""On-demand large fixture generator (--large <dir>). Streams to keep memory tiny."""

from __future__ import annotations

import datetime as dt
import json
from pathlib import Path

from .common import COMPONENTS, DETECTION_SOURCES, make_rng
from .formats import SUPPLEMENTARY_NOTES
from .oscal import OSCAL_XML_NS

MB = 1024 * 1024


def _write_large_oscal_ssp_json(path: Path, target_bytes: int = 100 * MB) -> None:
    """Stream a valid >= 100 MB OSCAL 1.1.2 JSON SSP."""
    pad = (
        "Synthetic control implementation details verifying baseline hardening, "
        "automated configuration compliance, and periodic access review evidence. "
    ) * 6
    with path.open("w", encoding="utf-8") as f:
        f.write(
            '{\n  "system-security-plan": {\n'
            '    "uuid": "90000000-0000-4000-8000-000000000001",\n'
            '    "metadata": {\n'
            '      "title": "Large Scale Example System Security Plan",\n'
            '      "last-modified": "2026-10-15T12:00:00Z",\n'
            '      "version": "1.0",\n'
            '      "oscal-version": "1.1.2"\n'
            "    },\n"
            '    "import-profile": {"href": "profile.json"},\n'
            '    "system-characteristics": {\n'
            '      "system-ids": [{"id": "SYS-LARGE-001"}],\n'
            '      "system-name": "Large Example Platform",\n'
            '      "description": "Streaming benchmark SSP.",\n'
            '      "security-sensitivity-level": "moderate",\n'
            '      "status": {"state": "operational"}\n'
            "    },\n"
            '    "system-implementation": {"users": [], "components": []},\n'
            '    "control-implementation": {\n'
            '      "description": "Large synthetic control set.",\n'
            '      "implemented-requirements": [\n'
        )
        idx = 0
        while f.tell() < target_bytes:
            sep = ",\n" if idx > 0 else ""
            f.write(
                f'{sep}        {{"uuid":"90000000-0000-4000-8001-{idx:012d}",'
                f'"control-id":"ac-{(idx % 25) + 1}",'
                f'"props":[{{"name":"implementation-status","value":"implemented"}}],'
                f'"statements":[{{"statement-id":"ac-{(idx % 25) + 1}_smt.{idx}",'
                f'"uuid":"90000000-0000-4000-8002-{idx:012d}",'
                f'"description":"Record {idx}: {pad}"}}]}}'
            )
            idx += 1
        f.write("\n      ]\n    }\n  }\n}\n")


def _write_large_oscal_sar_xml(path: Path, target_bytes: int = 300 * MB) -> None:
    """Stream a valid >= 300 MB OSCAL 1.1.2 XML Assessment Results."""
    pad = (
        "Synthetic observation record documenting automated control verification "
        "on test host 198.51.100.10 across scheduled assessment cycles. "
    ) * 8
    with path.open("w", encoding="utf-8") as f:
        f.write(
            '<?xml version="1.0" encoding="UTF-8"?>\n'
            f'<assessment-results xmlns="{OSCAL_XML_NS}" uuid="91000000-0000-4000-8000-000000000001">\n'
            "  <metadata>\n"
            "    <title>Large Scale Example Assessment Results</title>\n"
            "    <last-modified>2026-10-15T12:00:00Z</last-modified>\n"
            "    <version>1.0</version>\n"
            "    <oscal-version>1.1.2</oscal-version>\n"
            "  </metadata>\n"
            '  <import-ap href="sap.xml"/>\n'
            '  <result uuid="91000000-0000-4000-8000-000000000002">\n'
            "    <title>Large Benchmark Result</title>\n"
            "    <description><p>Streaming benchmark XML SAR.</p></description>\n"
            "    <start>2026-10-01T00:00:00Z</start>\n"
        )
        idx = 0
        while f.tell() < target_bytes:
            f.write(
                f'    <observation uuid="91000000-0000-4000-8001-{idx:012d}">\n'
                f"      <title>Observation {idx}</title>\n"
                f"      <description><p>{pad}</p></description>\n"
                "      <method>EXAMINE</method>\n"
                "      <collected>2026-10-15T12:00:00Z</collected>\n"
                "    </observation>\n"
            )
            idx += 1
        f.write("  </result>\n</assessment-results>\n")


def _write_large_generic_json_array(path: Path, target_bytes: int = 500 * MB) -> None:
    """Stream a valid >= 500 MB generic JSON array."""
    pad = "Synthetic telemetry payload for 500 MB streaming index verification. " * 14
    with path.open("w", encoding="utf-8") as f:
        f.write("[\n")
        idx = 0
        while f.tell() < target_bytes:
            sep = ",\n" if idx > 0 else ""
            f.write(
                f'{sep}  {{"id":{idx},"host":"node-{idx % 200}.example.net",'
                f'"ip":"203.0.113.{(idx % 250) + 1}","payload":"{pad}"}}'
            )
            idx += 1
        f.write("\n]\n")


def _write_large_yaml(path: Path, target_bytes: int = 60 * MB) -> None:
    """Stream a valid >= 60 MB YAML document."""
    pad = "Synthetic YAML entry for large-file parser threshold benchmarking. " * 8
    with path.open("w", encoding="utf-8") as f:
        f.write(
            "system-security-plan:\n"
            "  uuid: 92000000-0000-4000-8000-000000000001\n"
            "  metadata:\n"
            "    title: Large Scale Example YAML Document\n"
            "    last-modified: \"2026-10-15T12:00:00Z\"\n"
            "    version: \"1.0\"\n"
            "    oscal-version: \"1.1.2\"\n"
            "  records:\n"
        )
        idx = 0
        while f.tell() < target_bytes:
            f.write(
                f"    - id: {idx}\n"
                f"      component: {COMPONENTS[idx % len(COMPONENTS)]}\n"
                f"      notes: \"{pad}\"\n"
            )
            idx += 1


def _write_large_vuln_report_200k(path: Path, count: int = 200_000) -> None:
    """Stream a 200,000-finding vulnerability report matching Cobalt's schema."""
    rng = make_rng("large-vuln-200k")
    end_d = dt.date(2026, 10, 31)
    with path.open("w", encoding="utf-8") as f:
        f.write(
            '{\n'
            '  "reportId": "COB-VR-LARGE-200K",\n'
            '  "provider": "Cobalt Example Systems",\n'
            '  "reportDate": "2026-10-31T23:00:00Z",\n'
            '  "reportPeriod": {"from": "2026-10-01", "to": "2026-10-31"},\n'
            '  "findings": [\n'
        )
        for idx in range(count):
            roll = rng.randrange(100)
            if roll < 42:
                disp = "open"
            elif roll < 62:
                disp = "accepted"
            elif roll < 77:
                disp = "false positive"
            else:
                disp = "fixed"
            detected = end_d - dt.timedelta(days=rng.randint(0, 89))
            due = detected + dt.timedelta(days=rng.choice((15, 30, 60, 90)))
            comp = COMPONENTS[rng.randrange(len(COMPONENTS))]
            src = DETECTION_SOURCES[rng.randrange(len(DETECTION_SOURCES))]

            rec: dict[str, object] = {
                "findingId": f"COB-200K-{idx + 1:06d}",
                "disposition": disp,
                "detectionSource": src,
                "detectedDate": detected.isoformat(),
                "component": comp,
                "description": f"Synthetic large-scale finding {idx + 1} on {comp}.",
            }
            if idx % 29 != 0:
                rec["internetReachable"] = rng.random() < 0.38
            if idx % 31 != 0:
                rec["likelyExploitable"] = rng.random() < 0.32
            if idx % 23 != 0:
                rec["impactRating"] = rng.randint(0, 5)
            if idx % 19 != 0:
                rec["overdue"] = (disp == "open") and (rng.random() < 0.25)
            if disp in ("open", "accepted") or idx % 4 == 0:
                rec["dueDate"] = due.isoformat()
            if idx % 4 == 0:
                rec["supplementaryRiskInformation"] = SUPPLEMENTARY_NOTES[
                    idx % len(SUPPLEMENTARY_NOTES)
                ]
            sep = ",\n" if idx > 0 else ""
            f.write(sep + "    " + json.dumps(rec, separators=(",", ":")))
        f.write("\n  ]\n}\n")


def generate_large_files(target_dir: Path) -> None:
    """Generate all five large benchmark files into target_dir."""
    target_dir.mkdir(parents=True, exist_ok=True)
    _write_large_oscal_ssp_json(target_dir / "large-oscal-ssp-100mb.json")
    _write_large_oscal_sar_xml(target_dir / "large-oscal-sar-300mb.xml")
    _write_large_generic_json_array(target_dir / "large-generic-array-500mb.json")
    _write_large_yaml(target_dir / "large-oscal-ssp-60mb.yaml")
    _write_large_vuln_report_200k(target_dir / "large-vuln-report-200k.json")
