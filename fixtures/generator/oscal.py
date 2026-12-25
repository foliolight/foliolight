# SPDX-FileCopyrightText: The Foliolight Contributors
# SPDX-License-Identifier: Apache-2.0
"""Deterministic OSCAL 1.1.2 generators for JSON, XML, and YAML."""

from __future__ import annotations

import json
import random
from typing import Any
from xml.sax.saxutils import escape, quoteattr

from .common import (
    b64_str,
    det_uuid,
    doc_ipv4,
    make_png_bytes,
    make_rng,
    make_svg_bytes,
    person_record,
)

OSCAL_VERSION = "1.1.2"
OSCAL_XML_NS = "http://csrc.nist.gov/ns/oscal/1.0"

CONTROL_SPECS = [
    ("ac-1", "Access Control Policy and Procedures", "implemented",
     "Written access control policies are reviewed every 365 days by the security team."),
    ("ac-2", "Account Management", "implemented",
     "Accounts are provisioned through centralized identity workflows with quarterly access reviews."),
    ("ac-3", "Access Enforcement", "implemented",
     "Role-based authorization policies enforce least privilege across every service endpoint."),
    ("au-2", "Event Logging", "implemented",
     "Authentication, authorization, and administrative changes emit structured audit events."),
    ("au-6", "Audit Record Review", "implemented",
     "Automated alerts correlate anomalous audit patterns and create incident tickets."),
    ("cm-2", "Baseline Configuration", "implemented",
     "Immutable infrastructure templates maintain versioned system baselines."),
    ("cm-6", "Configuration Settings", "planned",
     "Hardening benchmarks are enforced through automated compliance checks."),
    ("ia-2", "Identification and Authentication", "implemented",
     "Phishing-resistant multi-factor authentication is mandatory for all privileged access."),
    ("ir-4", "Incident Handling", "partial",
     "Runbooks cover detection, containment, eradication, and post-incident review."),
    ("pe-3", "Physical Access Control", "not-applicable",
     "Inherited from the underlying hosting facility physical security boundary."),
    ("ra-5", "Vulnerability Monitoring and Scanning", "implemented",
     "Container images and hosts are scanned continuously for known vulnerabilities."),
    ("sc-7", "Boundary Protection", "implemented",
     "Ingress and egress traffic passes through inspected gateway subnets with deny-by-default rules."),
    ("sc-8", "Transmission Confidentiality", "implemented",
     "All external and internal service connections require TLS 1.3 with managed certificates."),
    ("si-2", "Flaw Remediation", "alternative",
     "Compensating runtime controls mitigate vulnerabilities pending scheduled patch windows."),
]


def _yaml_scalar(value: Any) -> str:
    if value is None:
        return "null"
    if isinstance(value, bool):
        return "true" if value else "false"
    if isinstance(value, (int, float)):
        return str(value)
    text = str(value)
    if "\n" in text:
        return json.dumps(text, ensure_ascii=False)
    # Quote strings that could be ambiguous or contain YAML syntax chars.
    lower = text.lower()
    needs_quote = (
        text == ""
        or lower in ("true", "false", "null", "~", "yes", "no", "on", "off")
        or text[0] in "-?:,[]{}#&*!|>'\"%@` "
        or text[-1] == " "
        or any(ch in text for ch in (": ", " #", "\t", '"', "'", "\r"))
        or text.replace(".", "", 1).replace("-", "", 1).isdigit()
    )
    if needs_quote:
        return json.dumps(text, ensure_ascii=False)
    return text


def to_yaml(data: Any, indent: int = 0) -> str:
    """Emit clean, deterministic YAML 1.2 with no anchors or aliases."""
    pad = " " * indent
    if isinstance(data, dict):
        if not data:
            return "{}"
        lines: list[str] = []
        for k, v in data.items():
            key_str = _yaml_scalar(k)
            if isinstance(v, (dict, list)) and v:
                lines.append(f"{pad}{key_str}:")
                lines.append(to_yaml(v, indent + 2))
            else:
                lines.append(f"{pad}{key_str}: {_yaml_scalar(v)}")
        return "\n".join(lines)
    if isinstance(data, list):
        if not data:
            return "[]"
        lines = []
        for item in data:
            if isinstance(item, dict) and item:
                items = list(item.items())
                first_k, first_v = items[0]
                if isinstance(first_v, (dict, list)) and first_v:
                    lines.append(f"{pad}- {_yaml_scalar(first_k)}:")
                    lines.append(to_yaml(first_v, indent + 4))
                else:
                    lines.append(f"{pad}- {_yaml_scalar(first_k)}: {_yaml_scalar(first_v)}")
                for k, v in items[1:]:
                    if isinstance(v, (dict, list)) and v:
                        lines.append(f"{pad}  {_yaml_scalar(k)}:")
                        lines.append(to_yaml(v, indent + 4))
                    else:
                        lines.append(f"{pad}  {_yaml_scalar(k)}: {_yaml_scalar(v)}")
            elif isinstance(item, list) and item:
                lines.append(f"{pad}-")
                lines.append(to_yaml(item, indent + 2))
            else:
                lines.append(f"{pad}- {_yaml_scalar(item)}")
        return "\n".join(lines)
    return f"{pad}{_yaml_scalar(data)}"


def _metadata(
    rng: random.Random,
    title: str,
    version: str,
    last_modified: str | None,
    domain: str,
    org_name: str,
    ext_ns: str,
) -> tuple[dict[str, Any], str]:
    party_uuid = det_uuid(rng)
    p = person_record(0, domain)
    meta: dict[str, Any] = {
        "title": title,
        "version": version,
        "oscal-version": OSCAL_VERSION,
        "props": [
            {"name": "example-system-tier", "ns": ext_ns, "value": "moderate"},
        ],
        "roles": [
            {"id": "system-owner", "title": "System Owner"},
            {"id": "security-lead", "title": "Information System Security Lead"},
        ],
        "parties": [
            {
                "uuid": party_uuid,
                "type": "organization",
                "name": org_name,
                "email-addresses": [p["email"]],
                "telephone-numbers": [{"type": "office", "number": p["phone"]}],
                "links": [{"href": f"https://{domain}", "rel": "homepage"}],
            }
        ],
        "responsible-parties": [
            {"role-id": "system-owner", "party-uuids": [party_uuid]},
        ],
    }
    if last_modified is not None:
        meta["last-modified"] = last_modified
        meta["published"] = last_modified
    return meta, party_uuid


def build_ssp(
    provider: str,
    domain: str,
    version: str,
    last_modified: str | None,
    salt: str,
    profile_href: str = "../Other/profile-moderate.json",
    variant: str = "current",
    include_back_matter: bool = True,
) -> dict[str, Any]:
    """Build a synthetic OSCAL 1.1.2 System Security Plan dict."""
    rng = make_rng(salt)
    ssp_uuid = det_uuid(rng)
    comp_uuid = det_uuid(rng)
    res_png_uuid = det_uuid(rng)
    res_svg_uuid = det_uuid(rng)
    res_pdf_uuid = det_uuid(rng)
    res_docx_uuid = det_uuid(rng)
    res_remote_uuid = det_uuid(rng)
    ext_ns = f"https://{domain}/ns/oscal-ext"

    meta, party_uuid = _metadata(
        rng,
        f"{provider} System Security Plan ({version})",
        version,
        last_modified,
        domain,
        provider,
        ext_ns,
    )

    # Controlled differences between July (older) and October (current) versions.
    controls = list(CONTROL_SPECS)
    if variant == "older":
        controls = [
            (cid, title, "planned" if cid == "cm-6" else status, desc)
            for cid, title, status, desc in controls
        ]
    elif variant == "current":
        updated = []
        for cid, title, status, desc in controls:
            if cid == "pe-3":
                continue  # Removed in October version for comment drift testing.
            if cid == "ac-2":
                desc = (
                    "Accounts are provisioned through automated identity federation with "
                    "monthly privileged access reviews and 15-minute idle session timeouts."
                )
            elif cid == "cm-6":
                status = "implemented"
                desc = "Hardening benchmarks are continuously verified and enforced across all nodes."
            updated.append((cid, title, status, desc))
        updated.append(
            (
                "si-4",
                "System Monitoring",
                "implemented",
                "Continuous telemetry monitors endpoints, containers, and ingress traffic.",
            )
        )
        controls = updated

    implemented_reqs = []
    for cid, title, status, desc in controls:
        req_uuid = det_uuid(rng)
        stmt_uuid = det_uuid(rng)
        by_comp_uuid = det_uuid(rng)
        implemented_reqs.append(
            {
                "uuid": req_uuid,
                "control-id": cid,
                "props": [
                    {"name": "implementation-status", "value": status},
                    {"name": "control-title", "ns": ext_ns, "value": title},
                ],
                "links": [
                    {"href": f"#{res_png_uuid}", "rel": "reference", "text": "Boundary diagram"},
                ],
                "statements": [
                    {
                        "statement-id": f"{cid}_smt.a",
                        "uuid": stmt_uuid,
                        "by-components": [
                            {
                                "component-uuid": comp_uuid,
                                "uuid": by_comp_uuid,
                                "description": f"{desc}\n\n- Verified by automated checks.\n- Reviewed in {version}.",
                                "implementation-status": {"state": status},
                            }
                        ],
                    }
                ],
            }
        )

    ssp: dict[str, Any] = {
        "uuid": ssp_uuid,
        "metadata": meta,
        "import-profile": {"href": profile_href},
        "system-characteristics": {
            "system-ids": [{"identifier-type": f"https://{domain}/ns/sys-id", "id": f"SYS-{provider[:3].upper()}-001"}],
            "system-name": f"{provider} Core Platform",
            "system-name-short": f"{provider.split()[0].upper()}-CORE",
            "description": (
                f"Synthetic cloud platform operated by {provider} for automated viewer testing.\n\n"
                f"Primary ingress documentation IP: `{doc_ipv4(rng)}`."
            ),
            "security-sensitivity-level": "moderate",
            "system-information": {
                "information-types": [
                    {
                        "uuid": det_uuid(rng),
                        "title": "Synthetic Operational Telemetry",
                        "description": "Non-sensitive synthetic records generated for viewer tests.",
                        "confidentiality-impact": {"base": "fips-199-moderate"},
                        "integrity-impact": {"base": "fips-199-moderate"},
                        "availability-impact": {"base": "fips-199-low"},
                    }
                ]
            },
            "security-impact-level": {
                "security-objective-confidentiality": "fips-199-moderate",
                "security-objective-integrity": "fips-199-moderate",
                "security-objective-availability": "fips-199-low",
            },
            "status": {"state": "operational"},
            "authorization-boundary": {
                "description": f"All compute and storage services within the {provider} synthetic enclave.",
                "diagrams": [
                    {
                        "uuid": det_uuid(rng),
                        "description": "System authorization boundary diagram",
                        "links": [{"href": f"#{res_png_uuid}", "rel": "diagram"}],
                        "caption": f"{provider} Authorization Boundary",
                    }
                ],
            },
        },
        "system-implementation": {
            "users": [
                {
                    "uuid": det_uuid(rng),
                    "title": "Platform Administrator",
                    "role-ids": ["security-lead"],
                    "authorized-privileges": [
                        {
                            "title": "Configuration Management",
                            "functions-performed": ["Review baselines", "Approve changes"],
                        }
                    ],
                }
            ],
            "components": [
                {
                    "uuid": comp_uuid,
                    "type": "this-system",
                    "title": f"{provider} Application Plane",
                    "description": "Primary workload services and management API.",
                    "status": {"state": "operational"},
                    "responsible-roles": [
                        {"role-id": "system-owner", "party-uuids": [party_uuid]}
                    ],
                }
            ],
        },
        "control-implementation": {
            "description": f"Control implementation statements for {provider} ({version}).",
            "implemented-requirements": implemented_reqs,
        },
    }

    if include_back_matter:
        png_bytes = make_png_bytes(48, 32, (245, 158, 11))
        svg_bytes = make_svg_bytes(
            f"{provider} Data Flow",
            f"Synthetic diagram ({version}) - {doc_ipv4(rng)}",
        )
        ssp["back-matter"] = {
            "resources": [
                {
                    "uuid": res_png_uuid,
                    "title": "Authorization Boundary Diagram (Inline PNG)",
                    "description": "Embedded base64 PNG placeholder diagram.",
                    "base64": {
                        "filename": "boundary-inline.png",
                        "media-type": "image/png",
                        "value": b64_str(png_bytes),
                    },
                    "rlinks": [
                        {"href": "boundary-diagram.png", "media-type": "image/png"}
                    ],
                },
                {
                    "uuid": res_svg_uuid,
                    "title": "Data Flow Diagram (Inline SVG)",
                    "description": "Embedded base64 SVG diagram without scripts.",
                    "base64": {
                        "filename": "data-flow.svg",
                        "media-type": "image/svg+xml",
                        "value": b64_str(svg_bytes),
                    },
                },
                {
                    "uuid": res_pdf_uuid,
                    "title": "System Overview Document (PDF)",
                    "description": "Relative link to local PDF placeholder.",
                    "rlinks": [
                        {"href": "system-overview.pdf", "media-type": "application/pdf"}
                    ],
                },
                {
                    "uuid": res_docx_uuid,
                    "title": "Control Appendix (DOCX)",
                    "description": "Relative link to local DOCX placeholder.",
                    "rlinks": [
                        {
                            "href": "control-appendix.docx",
                            "media-type": "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
                        }
                    ],
                },
                {
                    "uuid": res_remote_uuid,
                    "title": "External Policy Reference (Copyable URL Only)",
                    "description": "Remote URL shown as copyable text, never fetched.",
                    "rlinks": [
                        {
                            "href": f"https://{domain}/docs/security-overview.pdf",
                            "media-type": "application/pdf",
                        }
                    ],
                },
            ]
        }

    return {"system-security-plan": ssp}


def build_sap(
    provider: str,
    domain: str,
    version: str,
    last_modified: str,
    salt: str,
    ssp_href: str,
) -> dict[str, Any]:
    rng = make_rng(salt)
    ext_ns = f"https://{domain}/ns/oscal-ext"
    meta, _ = _metadata(
        rng,
        f"{provider} Security Assessment Plan ({version})",
        version,
        last_modified,
        domain,
        provider,
        ext_ns,
    )
    return {
        "assessment-plan": {
            "uuid": det_uuid(rng),
            "metadata": meta,
            "import-ssp": {"href": ssp_href},
            "reviewed-controls": {
                "description": "Controls selected for annual independent verification.",
                "control-selections": [
                    {
                        "include-controls": [
                            {"control-id": cid} for cid, _, _, _ in CONTROL_SPECS[:8]
                        ]
                    }
                ],
            },
            "tasks": [
                {
                    "uuid": det_uuid(rng),
                    "type": "action",
                    "title": "Technical Verification and Interview Cycle",
                    "description": "Review configuration evidence and interview system operators.",
                }
            ],
        }
    }


def build_sar(
    provider: str,
    domain: str,
    version: str,
    last_modified: str,
    salt: str,
    sap_href: str,
) -> dict[str, Any]:
    rng = make_rng(salt)
    ext_ns = f"https://{domain}/ns/oscal-ext"
    meta, _ = _metadata(
        rng,
        f"{provider} Security Assessment Results ({version})",
        version,
        last_modified,
        domain,
        provider,
        ext_ns,
    )
    obs_uuid = det_uuid(rng)
    return {
        "assessment-results": {
            "uuid": det_uuid(rng),
            "metadata": meta,
            "import-ap": {"href": sap_href},
            "results": [
                {
                    "uuid": det_uuid(rng),
                    "title": f"Annual Assessment Result ({version})",
                    "description": "Synthetic assessment findings for viewer testing.",
                    "start": last_modified,
                    "reviewed-controls": {
                        "control-selections": [
                            {"include-controls": [{"control-id": "ac-2"}, {"control-id": "ra-5"}]}
                        ]
                    },
                    "observations": [
                        {
                            "uuid": obs_uuid,
                            "title": "Scanner Coverage Verification",
                            "description": "Automated scans ran on schedule across test hosts.",
                            "methods": ["EXAMINE", "TEST"],
                            "collected": last_modified,
                        }
                    ],
                    "findings": [
                        {
                            "uuid": det_uuid(rng),
                            "title": "Delayed Configuration Baseline Verification",
                            "description": "One test environment lagged behind baseline enforcement.",
                            "target": {
                                "type": "objective-id",
                                "target-id": "cm-6_obj",
                                "status": {"state": "not-satisfied"},
                            },
                            "related-observations": [{"observation-uuid": obs_uuid}],
                        }
                    ],
                }
            ],
        }
    }


def build_poam(
    provider: str,
    domain: str,
    version: str,
    last_modified: str | None,
    salt: str,
    ssp_href: str,
    drift_stage: int = 0,
    regenerate_uuids: bool = False,
) -> dict[str, Any]:
    """Build OSCAL 1.1.2 POA&M.

    drift_stage:
      0 = baseline items (10 items, including one link to missing control zz-99)
      1 = 2 items removed, 2 added, 3 reworded, surviving UUIDs preserved
      2 = same items as stage 1 (plus minor edit) with all UUIDs regenerated
    """
    base_rng = make_rng(f"{salt}:base")
    meta_rng = make_rng(f"{salt}:meta:{drift_stage}:{version}")
    ext_ns = f"https://{domain}/ns/oscal-ext"
    meta, _ = _metadata(
        meta_rng,
        f"{provider} Plan of Action and Milestones ({version})",
        version,
        last_modified,
        domain,
        provider,
        ext_ns,
    )

    base_items = [
        ("POAM-001", "ac-2", "Automate stale account disablement checks", "open"),
        ("POAM-002", "au-6", "Expand log correlation rule set for API gateways", "open"),
        ("POAM-003", "cm-6", "Enforce baseline CIS checks on batch workers", "open"),
        ("POAM-004", "ia-2", "Migrate legacy service token rotation to short-lived keys", "open"),
        ("POAM-005", "ir-4", "Conduct tabletop exercise for regional failover", "open"),
        ("POAM-006", "ra-5", "Upgrade container base images to patched runtime", "open"),
        ("POAM-007", "sc-7", "Tighten egress allowlist on reporting subnet", "open"),
        ("POAM-008", "sc-8", "Disable deprecated cipher suites on internal proxy", "closed"),
        ("POAM-009", "si-2", "Reduce median patch deployment window for worker nodes", "open"),
        ("POAM-010", "zz-99", "Remediate unmapped control reference (missing control test)", "open"),
    ]
    item_uuids = {code: det_uuid(base_rng) for code, _, _, _ in base_items}

    records = list(base_items)
    if drift_stage >= 1:
        # Remove POAM-002 and POAM-008.
        records = [r for r in records if r[0] not in ("POAM-002", "POAM-008")]
        # Reword POAM-001, POAM-004, POAM-006.
        reworded = []
        for code, cid, title, status in records:
            if code == "POAM-001":
                title = "Automate stale account disablement after 45 days of inactivity"
            elif code == "POAM-004":
                title = "Complete migration of all service tokens to ephemeral credentials"
            elif code == "POAM-006":
                title = "Rebuild container base images on hardened runtime release"
            reworded.append((code, cid, title, status))
        records = reworded
        # Add 2 new items.
        extra_rng = make_rng(f"{salt}:extra")
        item_uuids["POAM-011"] = det_uuid(extra_rng)
        item_uuids["POAM-012"] = det_uuid(extra_rng)
        records.append(("POAM-011", "si-4", "Add anomaly alerting for bulk export endpoints", "open"))
        records.append(("POAM-012", "ac-3", "Audit fine-grained tenant role bindings", "open"))

    regen_rng = make_rng(f"{salt}:regen:{version}")
    poam_items = []
    for code, cid, title, status in records:
        uid = det_uuid(regen_rng) if regenerate_uuids else item_uuids[code]
        poam_items.append(
            {
                "uuid": uid,
                "title": f"{code}: {title}",
                "description": f"Tracking remediation for control {cid.upper()} ({status}).",
                "props": [
                    {"name": "poam-id", "value": code},
                    {"name": "control-id", "value": cid},
                    {"name": "status", "value": status},
                ],
                "links": [
                    {"href": f"{ssp_href}#{cid}", "rel": "related", "text": f"Control {cid.upper()}"}
                ],
            }
        )

    return {
        "plan-of-action-and-milestones": {
            "uuid": det_uuid(meta_rng),
            "metadata": meta,
            "import-ssp": {"href": ssp_href},
            "poam-items": poam_items,
        }
    }


def build_catalog(provider: str, domain: str, last_modified: str, salt: str) -> dict[str, Any]:
    rng = make_rng(salt)
    ext_ns = f"https://{domain}/ns/oscal-ext"
    meta, _ = _metadata(
        rng,
        f"{provider} Example Control Catalog",
        "1.0",
        last_modified,
        domain,
        provider,
        ext_ns,
    )
    return {
        "catalog": {
            "uuid": det_uuid(rng),
            "metadata": meta,
            "groups": [
                {
                    "id": "ac",
                    "title": "Access Control",
                    "controls": [
                        {
                            "id": cid,
                            "title": title,
                            "parts": [{"id": f"{cid}_smt", "name": "statement", "prose": desc}],
                        }
                        for cid, title, _, desc in CONTROL_SPECS[:3]
                    ],
                },
                {
                    "id": "ra",
                    "title": "Risk Assessment",
                    "controls": [
                        {
                            "id": cid,
                            "title": title,
                            "parts": [{"id": f"{cid}_smt", "name": "statement", "prose": desc}],
                        }
                        for cid, title, _, desc in CONTROL_SPECS
                        if cid == "ra-5"
                    ],
                },
            ],
        }
    }


def build_profile(
    provider: str, domain: str, last_modified: str, salt: str, catalog_href: str
) -> dict[str, Any]:
    rng = make_rng(salt)
    ext_ns = f"https://{domain}/ns/oscal-ext"
    meta, _ = _metadata(
        rng,
        f"{provider} Moderate Baseline Profile",
        "1.0",
        last_modified,
        domain,
        provider,
        ext_ns,
    )
    return {
        "profile": {
            "uuid": det_uuid(rng),
            "metadata": meta,
            "imports": [
                {
                    "href": catalog_href,
                    "include-controls": [
                        {"with-ids": [cid for cid, _, _, _ in CONTROL_SPECS[:6]]}
                    ],
                }
            ],
        }
    }


def build_component_definition(
    provider: str, domain: str, last_modified: str, salt: str
) -> dict[str, Any]:
    rng = make_rng(salt)
    ext_ns = f"https://{domain}/ns/oscal-ext"
    meta, _ = _metadata(
        rng,
        f"{provider} Reusable Component Definition",
        "1.0",
        last_modified,
        domain,
        provider,
        ext_ns,
    )
    return {
        "component-definition": {
            "uuid": det_uuid(rng),
            "metadata": meta,
            "components": [
                {
                    "uuid": det_uuid(rng),
                    "type": "software",
                    "title": f"{provider} Identity Broker",
                    "description": "Centralized synthetic identity and policy enforcement component.",
                    "props": [{"name": "component-tier", "ns": ext_ns, "value": "core"}],
                }
            ],
        }
    }


def _xml_metadata(meta: dict[str, Any], indent: int = 2) -> list[str]:
    p = " " * indent
    lines = [f"{p}<metadata>"]
    lines.append(f"{p}  <title>{escape(meta['title'])}</title>")
    if "published" in meta:
        lines.append(f"{p}  <published>{escape(meta['published'])}</published>")
    if "last-modified" in meta:
        lines.append(f"{p}  <last-modified>{escape(meta['last-modified'])}</last-modified>")
    lines.append(f"{p}  <version>{escape(meta['version'])}</version>")
    lines.append(f"{p}  <oscal-version>{escape(meta['oscal-version'])}</oscal-version>")
    for prop in meta.get("props", ()):
        ns_attr = f" ns={quoteattr(prop['ns'])}" if "ns" in prop else ""
        lines.append(
            f"{p}  <prop name={quoteattr(prop['name'])}{ns_attr} value={quoteattr(prop['value'])}/>"
        )
    for role in meta.get("roles", ()):
        lines.append(f"{p}  <role id={quoteattr(role['id'])}>")
        lines.append(f"{p}    <title>{escape(role['title'])}</title>")
        lines.append(f"{p}  </role>")
    for party in meta.get("parties", ()):
        lines.append(
            f"{p}  <party uuid={quoteattr(party['uuid'])} type={quoteattr(party['type'])}>"
        )
        lines.append(f"{p}    <name>{escape(party['name'])}</name>")
        for email in party.get("email-addresses", ()):
            lines.append(f"{p}    <email-address>{escape(email)}</email-address>")
        for tel in party.get("telephone-numbers", ()):
            lines.append(
                f"{p}    <telephone-number type={quoteattr(tel['type'])}>{escape(tel['number'])}</telephone-number>"
            )
        lines.append(f"{p}  </party>")
    for rp in meta.get("responsible-parties", ()):
        lines.append(f"{p}  <responsible-party role-id={quoteattr(rp['role-id'])}>")
        for pu in rp.get("party-uuids", ()):
            lines.append(f"{p}    <party-uuid>{escape(pu)}</party-uuid>")
        lines.append(f"{p}  </responsible-party>")
    lines.append(f"{p}</metadata>")
    return lines


def ssp_to_xml(ssp_doc: dict[str, Any]) -> str:
    """Serialize an OSCAL SSP dict to namespaced OSCAL 1.1.2 XML."""
    ssp = ssp_doc["system-security-plan"]
    sc = ssp["system-characteristics"]
    lines = [
        '<?xml version="1.0" encoding="UTF-8"?>',
        f'<system-security-plan xmlns={quoteattr(OSCAL_XML_NS)} uuid={quoteattr(ssp["uuid"])}>',
    ]
    lines.extend(_xml_metadata(ssp["metadata"]))
    lines.append(f'  <import-profile href={quoteattr(ssp["import-profile"]["href"])}/>')
    lines.append("  <system-characteristics>")
    for sid in sc["system-ids"]:
        lines.append(
            f'    <system-id identifier-type={quoteattr(sid["identifier-type"])}>{escape(sid["id"])}</system-id>'
        )
    lines.append(f'    <system-name>{escape(sc["system-name"])}</system-name>')
    lines.append(f'    <system-name-short>{escape(sc["system-name-short"])}</system-name-short>')
    lines.append(f'    <description><p>{escape(sc["description"])}</p></description>')
    lines.append(
        f'    <security-sensitivity-level>{escape(sc["security-sensitivity-level"])}</security-sensitivity-level>'
    )
    lines.append(f'    <status state={quoteattr(sc["status"]["state"])}/>')
    lines.append("  </system-characteristics>")
    lines.append("  <system-implementation>")
    for comp in ssp["system-implementation"]["components"]:
        lines.append(
            f'    <component uuid={quoteattr(comp["uuid"])} type={quoteattr(comp["type"])}>'
        )
        lines.append(f'      <title>{escape(comp["title"])}</title>')
        lines.append(f'      <description><p>{escape(comp["description"])}</p></description>')
        lines.append(f'      <status state={quoteattr(comp["status"]["state"])}/>')
        lines.append("    </component>")
    lines.append("  </system-implementation>")
    ci = ssp["control-implementation"]
    lines.append("  <control-implementation>")
    lines.append(f'    <description><p>{escape(ci["description"])}</p></description>')
    for req in ci["implemented-requirements"]:
        lines.append(
            f'    <implemented-requirement uuid={quoteattr(req["uuid"])} control-id={quoteattr(req["control-id"])}>'
        )
        for prop in req.get("props", ()):
            ns_attr = f' ns={quoteattr(prop["ns"])}' if "ns" in prop else ""
            lines.append(
                f'      <prop name={quoteattr(prop["name"])}{ns_attr} value={quoteattr(prop["value"])}/>'
            )
        for stmt in req.get("statements", ()):
            lines.append(
                f'      <statement statement-id={quoteattr(stmt["statement-id"])} uuid={quoteattr(stmt["uuid"])}>'
            )
            for bc in stmt.get("by-components", ()):
                lines.append(
                    f'        <by-component component-uuid={quoteattr(bc["component-uuid"])} uuid={quoteattr(bc["uuid"])}>'
                )
                lines.append(f'          <description><p>{escape(bc["description"])}</p></description>')
                lines.append(
                    f'          <implementation-status state={quoteattr(bc["implementation-status"]["state"])}/>'
                )
                lines.append("        </by-component>")
            lines.append("      </statement>")
        lines.append("    </implemented-requirement>")
    lines.append("  </control-implementation>")
    lines.append("</system-security-plan>")
    return "\n".join(lines) + "\n"


def sap_to_xml(sap_doc: dict[str, Any]) -> str:
    sap = sap_doc["assessment-plan"]
    lines = [
        '<?xml version="1.0" encoding="UTF-8"?>',
        f'<assessment-plan xmlns={quoteattr(OSCAL_XML_NS)} uuid={quoteattr(sap["uuid"])}>',
    ]
    lines.extend(_xml_metadata(sap["metadata"]))
    lines.append(f'  <import-ssp href={quoteattr(sap["import-ssp"]["href"])}/>')
    lines.append("  <reviewed-controls>")
    lines.append(f'    <description><p>{escape(sap["reviewed-controls"]["description"])}</p></description>')
    for sel in sap["reviewed-controls"]["control-selections"]:
        lines.append("    <control-selection>")
        for inc in sel["include-controls"]:
            lines.append(f'      <include-control control-id={quoteattr(inc["control-id"])}/>')
        lines.append("    </control-selection>")
    lines.append("  </reviewed-controls>")
    for task in sap["tasks"]:
        lines.append(f'  <task uuid={quoteattr(task["uuid"])} type={quoteattr(task["type"])}>')
        lines.append(f'    <title>{escape(task["title"])}</title>')
        lines.append(f'    <description><p>{escape(task["description"])}</p></description>')
        lines.append("  </task>")
    lines.append("</assessment-plan>")
    return "\n".join(lines) + "\n"


def sar_to_xml(sar_doc: dict[str, Any]) -> str:
    sar = sar_doc["assessment-results"]
    lines = [
        '<?xml version="1.0" encoding="UTF-8"?>',
        f'<assessment-results xmlns={quoteattr(OSCAL_XML_NS)} uuid={quoteattr(sar["uuid"])}>',
    ]
    lines.extend(_xml_metadata(sar["metadata"]))
    lines.append(f'  <import-ap href={quoteattr(sar["import-ap"]["href"])}/>')
    for res in sar["results"]:
        lines.append(f'  <result uuid={quoteattr(res["uuid"])}>')
        lines.append(f'    <title>{escape(res["title"])}</title>')
        lines.append(f'    <description><p>{escape(res["description"])}</p></description>')
        lines.append(f'    <start>{escape(res["start"])}</start>')
        for obs in res.get("observations", ()):
            lines.append(f'    <observation uuid={quoteattr(obs["uuid"])}>')
            lines.append(f'      <title>{escape(obs["title"])}</title>')
            lines.append(f'      <description><p>{escape(obs["description"])}</p></description>')
            for m in obs.get("methods", ()):
                lines.append(f"      <method>{escape(m)}</method>")
            lines.append(f'      <collected>{escape(obs["collected"])}</collected>')
            lines.append("    </observation>")
        for finding in res.get("findings", ()):
            lines.append(f'    <finding uuid={quoteattr(finding["uuid"])}>')
            lines.append(f'      <title>{escape(finding["title"])}</title>')
            lines.append(f'      <description><p>{escape(finding["description"])}</p></description>')
            t = finding["target"]
            lines.append(
                f'      <target type={quoteattr(t["type"])} target-id={quoteattr(t["target-id"])}>'
            )
            lines.append(f'        <status state={quoteattr(t["status"]["state"])}/>')
            lines.append("      </target>")
            lines.append("    </finding>")
        lines.append("  </result>")
    lines.append("</assessment-results>")
    return "\n".join(lines) + "\n"


def poam_to_xml(poam_doc: dict[str, Any]) -> str:
    poam = poam_doc["plan-of-action-and-milestones"]
    lines = [
        '<?xml version="1.0" encoding="UTF-8"?>',
        f'<plan-of-action-and-milestones xmlns={quoteattr(OSCAL_XML_NS)} uuid={quoteattr(poam["uuid"])}>',
    ]
    lines.extend(_xml_metadata(poam["metadata"]))
    lines.append(f'  <import-ssp href={quoteattr(poam["import-ssp"]["href"])}/>')
    for item in poam["poam-items"]:
        lines.append(f'  <poam-item uuid={quoteattr(item["uuid"])}>')
        lines.append(f'    <title>{escape(item["title"])}</title>')
        lines.append(f'    <description><p>{escape(item["description"])}</p></description>')
        for prop in item.get("props", ()):
            lines.append(
                f'    <prop name={quoteattr(prop["name"])} value={quoteattr(prop["value"])}/>'
            )
        for link in item.get("links", ()):
            lines.append(
                f'    <link href={quoteattr(link["href"])} rel={quoteattr(link["rel"])}>'
                f'<text>{escape(link["text"])}</text></link>'
            )
        lines.append("  </poam-item>")
    lines.append("</plan-of-action-and-milestones>")
    return "\n".join(lines) + "\n"


def catalog_to_xml(cat_doc: dict[str, Any]) -> str:
    cat = cat_doc["catalog"]
    lines = [
        '<?xml version="1.0" encoding="UTF-8"?>',
        f'<catalog xmlns={quoteattr(OSCAL_XML_NS)} uuid={quoteattr(cat["uuid"])}>',
    ]
    lines.extend(_xml_metadata(cat["metadata"]))
    for grp in cat["groups"]:
        lines.append(f'  <group id={quoteattr(grp["id"])}>')
        lines.append(f'    <title>{escape(grp["title"])}</title>')
        for ctrl in grp["controls"]:
            lines.append(f'    <control id={quoteattr(ctrl["id"])}>')
            lines.append(f'      <title>{escape(ctrl["title"])}</title>')
            for part in ctrl.get("parts", ()):
                lines.append(
                    f'      <part id={quoteattr(part["id"])} name={quoteattr(part["name"])}>'
                    f'<p>{escape(part["prose"])}</p></part>'
                )
            lines.append("    </control>")
        lines.append("  </group>")
    lines.append("</catalog>")
    return "\n".join(lines) + "\n"


def profile_to_xml(prof_doc: dict[str, Any]) -> str:
    prof = prof_doc["profile"]
    lines = [
        '<?xml version="1.0" encoding="UTF-8"?>',
        f'<profile xmlns={quoteattr(OSCAL_XML_NS)} uuid={quoteattr(prof["uuid"])}>',
    ]
    lines.extend(_xml_metadata(prof["metadata"]))
    for imp in prof["imports"]:
        lines.append(f'  <import href={quoteattr(imp["href"])}>')
        lines.append("    <include-controls>")
        for sel in imp["include-controls"]:
            for wid in sel["with-ids"]:
                lines.append(f"      <with-id>{escape(wid)}</with-id>")
        lines.append("    </include-controls>")
        lines.append("  </import>")
    lines.append("</profile>")
    return "\n".join(lines) + "\n"


def compdef_to_xml(cd_doc: dict[str, Any]) -> str:
    cd = cd_doc["component-definition"]
    lines = [
        '<?xml version="1.0" encoding="UTF-8"?>',
        f'<component-definition xmlns={quoteattr(OSCAL_XML_NS)} uuid={quoteattr(cd["uuid"])}>',
    ]
    lines.extend(_xml_metadata(cd["metadata"]))
    for comp in cd["components"]:
        lines.append(
            f'  <component uuid={quoteattr(comp["uuid"])} type={quoteattr(comp["type"])}>'
        )
        lines.append(f'    <title>{escape(comp["title"])}</title>')
        lines.append(f'    <description><p>{escape(comp["description"])}</p></description>')
        for prop in comp.get("props", ()):
            ns_attr = f' ns={quoteattr(prop["ns"])}' if "ns" in prop else ""
            lines.append(
                f'    <prop name={quoteattr(prop["name"])}{ns_attr} value={quoteattr(prop["value"])}/>'
            )
        lines.append("  </component>")
    lines.append("</component-definition>")
    return "\n".join(lines) + "\n"
