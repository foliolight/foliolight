# SPDX-FileCopyrightText: The Foliolight Contributors
# SPDX-License-Identifier: Apache-2.0
"""Files that scanners and build tools write: SARIF, CycloneDX and SPDX. Also a
list of change notifications and a set of public keys.

Every name, version and finding here is made up.
"""

from __future__ import annotations

import base64
import json
from pathlib import Path
from typing import Any
from xml.sax.saxutils import escape, quoteattr

from fixtures.generator.common import COMPONENTS, det_uuid, make_rng

RULES = (
    ("EX1001", "UncheckedInput", "Input is used without a check.", "error"),
    ("EX1002", "WeakRandom", "A predictable random number is used.", "warning"),
    ("EX1003", "OpenRedirect", "A web address from a request is followed.", "warning"),
    ("EX2001", "UnusedImport", "An import is never used.", "note"),
    ("EX2002", "LongFunction", "A function is very long.", "note"),
)
LICENSES = ("Apache-2.0", "MIT", "BSD-3-Clause", "MPL-2.0")
SEVERITIES = ("critical", "high", "medium", "low")
STATES = ("exploitable", "in_triage", "not_affected", "resolved")


def _sarif() -> dict[str, Any]:
    rng = make_rng("sarif")
    results = []
    for i in range(48):
        rule, _, summary, level = RULES[rng.randrange(len(RULES))]
        name = COMPONENTS[rng.randrange(len(COMPONENTS))]
        result: dict[str, Any] = {
            "ruleId": rule,
            "level": level,
            "message": {"text": f"{summary} Found in the example service {name}."},
            "locations": [
                {
                    "physicalLocation": {
                        "artifactLocation": {"uri": f"src/{name}/main.example"},
                        "region": {"startLine": rng.randint(1, 900)},
                    }
                }
            ],
            "baselineState": ("new", "unchanged", "unchanged", "updated")[i % 4],
            "guid": det_uuid(rng),
        }
        # Tools often leave the level to the rule.
        if i % 9 == 0:
            del result["level"]
        if i % 11 == 0:
            result["suppressions"] = [
                {"kind": "external", "justification": "Accepted in an example review."}
            ]
        results.append(result)
    rules = [
        {
            "id": rule,
            "name": name,
            "shortDescription": {"text": summary},
            "defaultConfiguration": {"level": level},
            "helpUri": f"https://example.com/rules/{rule}",
            "properties": {"tags": ["example"]},
        }
        for rule, name, summary, level in RULES
    ]
    return {
        "version": "2.1.0",
        "runs": [
            {
                "tool": {
                    "driver": {
                        "name": "Example Code Scanner",
                        "version": "3.2.1",
                        "organization": "Example Tools",
                        "informationUri": "https://example.com/scanner",
                        "rules": rules,
                    }
                },
                "invocations": [
                    {
                        "startTimeUtc": "2026-11-03T08:00:00Z",
                        "endTimeUtc": "2026-11-03T08:04:10Z",
                        "executionSuccessful": True,
                    }
                ],
                "results": results,
            }
        ],
    }


def _cyclonedx() -> dict[str, Any]:
    rng = make_rng("cyclonedx")
    components = []
    for i in range(36):
        name = f"example-{COMPONENTS[i % len(COMPONENTS)]}-{i:02d}"
        version = f"{rng.randint(0, 4)}.{rng.randint(0, 19)}.{rng.randint(0, 9)}"
        part: dict[str, Any] = {
            "type": "application" if i % 12 == 0 else "library",
            "bom-ref": f"part-{i:02d}",
            "name": name,
            "version": version,
            "scope": "optional" if i % 5 == 0 else "required",
            "purl": f"pkg:generic/{name}",
        }
        if i % 8 == 3:
            part["licenses"] = [{"license": {"name": "Example Commercial License"}}]
        elif i % 8 == 5:
            part["licenses"] = [{"expression": "MIT OR Apache-2.0"}]
        elif i % 8 != 7:
            part["licenses"] = [{"license": {"id": LICENSES[rng.randrange(4)]}}]
        if i == 0:
            part["components"] = [
                {"type": "library", "bom-ref": "inner-1", "name": "example-inner", "version": "1.0.0"}
            ]
        components.append(part)
    vulnerabilities = []
    for i in range(14):
        vulnerabilities.append(
            {
                "id": f"EXAMPLE-2026-{100 + i}",
                "source": {"name": "Example Advisories", "url": "https://example.org/advisories"},
                "ratings": [{"severity": SEVERITIES[rng.randrange(4)], "score": rng.randint(20, 98) / 10}],
                "description": "A made-up weakness for this example.",
                "published": f"2026-{1 + i % 11:02d}-15T00:00:00Z",
                "analysis": {"state": STATES[rng.randrange(4)]},
                "affects": [{"ref": f"part-{rng.randrange(36):02d}"} for _ in range(1 + i % 3)],
            }
        )
    return {
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "serialNumber": f"urn:uuid:{det_uuid(rng)}",
        "version": 1,
        "metadata": {
            "timestamp": "2026-11-03T09:00:00Z",
            "tools": {
                "components": [{"type": "application", "name": "Example Part Lister", "version": "0.9.0"}]
            },
            "component": {
                "type": "application",
                "bom-ref": "product",
                "name": "Aster Example Portal",
                "version": "2026.11",
            },
            "supplier": {"name": "Aster Example Cloud"},
        },
        "components": components,
        "services": [
            {
                "bom-ref": "service-1",
                "name": "Example Sign-in Service",
                "provider": {"name": "Aster Example Cloud"},
                "authenticated": True,
            }
        ],
        "dependencies": [
            {"ref": "product", "dependsOn": [f"part-{i:02d}" for i in range(6)]},
            {"ref": "part-00", "dependsOn": ["part-06", "part-07"]},
        ],
        "vulnerabilities": vulnerabilities,
    }


def _cyclonedx_xml(bom: dict[str, Any]) -> str:
    """The same content as the JSON file, in the order the XML schema wants."""
    out = ['<?xml version="1.0" encoding="UTF-8"?>']

    def tag(name: str, value: Any, depth: int) -> None:
        out.append(f"{'  ' * depth}<{name}>{escape(str(value))}</{name}>")

    def component(part: dict[str, Any], depth: int) -> None:
        pad = "  " * depth
        out.append(f"{pad}<component type={quoteattr(part['type'])} bom-ref={quoteattr(part.get('bom-ref', part['name']))}>")
        for key in ("name", "version", "scope"):
            if key in part:
                tag(key, part[key], depth + 1)
        if "licenses" in part:
            out.append(f"{pad}  <licenses>")
            for each in part["licenses"]:
                if "expression" in each:
                    tag("expression", each["expression"], depth + 2)
                else:
                    ((key, value),) = each["license"].items()
                    out.append(f"{pad}    <license><{key}>{escape(value)}</{key}></license>")
            out.append(f"{pad}  </licenses>")
        if "purl" in part:
            tag("purl", part["purl"], depth + 1)
        if "components" in part:
            out.append(f"{pad}  <components>")
            for inner in part["components"]:
                component(inner, depth + 2)
            out.append(f"{pad}  </components>")
        out.append(f"{pad}</component>")

    out.append(
        f'<bom xmlns="http://cyclonedx.org/schema/bom/1.5" serialNumber={quoteattr(bom["serialNumber"])} version="1">'
    )
    meta = bom["metadata"]
    out.append("  <metadata>")
    tag("timestamp", meta["timestamp"], 2)
    out.append("    <tools>")
    out.append("      <components>")
    component(meta["tools"]["components"][0], 4)
    out.append("      </components>")
    out.append("    </tools>")
    component(meta["component"], 2)
    out.append(f"    <supplier><name>{escape(meta['supplier']['name'])}</name></supplier>")
    out.append("  </metadata>")
    out.append("  <components>")
    for part in bom["components"]:
        component(part, 2)
    out.append("  </components>")
    out.append("  <services>")
    for service in bom["services"]:
        out.append(f"    <service bom-ref={quoteattr(service['bom-ref'])}>")
        out.append(f"      <provider><name>{escape(service['provider']['name'])}</name></provider>")
        tag("name", service["name"], 3)
        tag("authenticated", str(service["authenticated"]).lower(), 3)
        out.append("    </service>")
    out.append("  </services>")
    out.append("  <dependencies>")
    for each in bom["dependencies"]:
        out.append(f"    <dependency ref={quoteattr(each['ref'])}>")
        out.extend(f"      <dependency ref={quoteattr(ref)}/>" for ref in each["dependsOn"])
        out.append("    </dependency>")
    out.append("  </dependencies>")
    out.append("  <vulnerabilities>")
    for each in bom["vulnerabilities"]:
        rating = each["ratings"][0]
        out.append("    <vulnerability>")
        tag("id", each["id"], 3)
        out.append(f"      <source><name>{escape(each['source']['name'])}</name><url>{escape(each['source']['url'])}</url></source>")
        out.append(
            f"      <ratings><rating><score>{rating['score']}</score><severity>{rating['severity']}</severity></rating></ratings>"
        )
        tag("description", each["description"], 3)
        tag("published", each["published"], 3)
        out.append(f"      <analysis><state>{each['analysis']['state']}</state></analysis>")
        refs = "".join(f"<target><ref>{escape(a['ref'])}</ref></target>" for a in each["affects"])
        out.append(f"      <affects>{refs}</affects>")
        out.append("    </vulnerability>")
    out.append("  </vulnerabilities>")
    out.append("</bom>")
    return "\n".join(out) + "\n"


def _spdx() -> dict[str, Any]:
    rng = make_rng("spdx")
    packages = []
    relationships = [
        {"spdxElementId": "SPDXRef-DOCUMENT", "relationshipType": "DESCRIBES", "relatedSpdxElement": "SPDXRef-Package-00"}
    ]
    for i in range(24):
        name = f"example-{COMPONENTS[i % len(COMPONENTS)]}-{i:02d}"
        package: dict[str, Any] = {
            "SPDXID": f"SPDXRef-Package-{i:02d}",
            "name": name,
            "versionInfo": f"{rng.randint(0, 4)}.{rng.randint(0, 19)}.{rng.randint(0, 9)}",
            "downloadLocation": "NOASSERTION",
            "filesAnalyzed": False,
            "licenseConcluded": "NOASSERTION" if i % 6 == 0 else LICENSES[rng.randrange(4)],
            "licenseDeclared": LICENSES[rng.randrange(4)],
            "copyrightText": "NOASSERTION",
            "supplier": f"Organization: Example Supplier {'ABC'[i % 3]}",
            "primaryPackagePurpose": "APPLICATION" if i == 0 else "LIBRARY",
        }
        packages.append(package)
        if i:
            kind = "DEV_DEPENDENCY_OF" if i % 7 == 0 else "DEPENDENCY_OF"
            relationships.append(
                {
                    "spdxElementId": f"SPDXRef-Package-{i:02d}",
                    "relationshipType": kind,
                    "relatedSpdxElement": "SPDXRef-Package-00",
                }
            )
    files = [
        {
            "SPDXID": f"SPDXRef-File-{i}",
            "fileName": f"./src/module-{i}.example",
            "fileTypes": ["SOURCE"],
            "checksums": [{"algorithm": "SHA1", "checksumValue": f"{rng.getrandbits(160):040x}"}],
            "licenseConcluded": LICENSES[rng.randrange(4)],
            "licenseInfoInFiles": ["NOASSERTION"],
            "copyrightText": "NOASSERTION",
        }
        for i in range(6)
    ]
    return {
        "spdxVersion": "SPDX-2.3",
        "dataLicense": "CC0-1.0",
        "SPDXID": "SPDXRef-DOCUMENT",
        "name": "aster-example-portal",
        "documentNamespace": "https://example.com/spdx/aster-example-portal-2026.11",
        "creationInfo": {
            "created": "2026-11-03T09:30:00Z",
            "creators": ["Tool: example-part-lister-0.9.0", "Organization: Aster Example Cloud"],
        },
        "packages": packages,
        "files": files,
        "relationships": relationships,
    }


def _change_list() -> dict[str, Any]:
    """Several change notifications in one file, each with the published fields."""
    changes = []
    for i in range(12):
        name = COMPONENTS[i % len(COMPONENTS)]
        month = i % 4 + 1
        change: dict[str, Any] = {
            "certificationPackageOverviewUri": "https://example.com/packages/aster/overview.json",
            "changeType": "Transformative" if i % 3 == 2 else "Adaptive",
            "changeTypeExplanation": f"The example service {name} keeps its boundary.",
            "changeDescription": f"Move the example service {name} to a newer release.",
            "reason": "The older release is no longer maintained.",
            "customerImpact": "None expected. A short pause is possible.",
            "planAndTimeline": {
                "summary": "First the test system, then the rest over two weeks.",
                "plannedStart": f"2026-{month:02d}-05",
                "plannedCompletion": f"2026-{month:02d}-19",
                "milestones": [
                    {"milestoneDescription": "Test system finished", "targetDate": f"2026-{month:02d}-09"},
                    {"milestoneDescription": "All systems finished", "targetDate": f"2026-{month:02d}-19"},
                ],
            },
            "impactedControls": ["CM-3", "SI-2"] if i % 2 else ["CM-3"],
            "impactAnalysis": "Low risk. The older release can be put back for 14 days.",
        }
        if i % 5 == 0:
            change["relatedVulnerability"] = f"EX-VDR-{i:04d}"
        changes.append(change)
    return {"notifications": changes}


def _key_set() -> dict[str, Any]:
    """Public keys in form only: the numbers are random and belong to no key."""
    rng = make_rng("keys")

    def number(size: int) -> str:
        return base64.urlsafe_b64encode(rng.randbytes(size)).decode("ascii").rstrip("=")

    return {
        "keys": [
            {"kty": "EC", "use": "sig", "alg": "ES256", "kid": "example-key-1", "crv": "P-256", "x": number(32), "y": number(32)},
            {"kty": "OKP", "use": "sig", "alg": "EdDSA", "kid": "example-key-2", "crv": "Ed25519", "x": number(32)},
            {"kty": "RSA", "use": "enc", "alg": "RSA-OAEP-256", "kid": "example-key-3", "n": number(256), "e": "AQAB"},
        ]
    }


def generate_tool_fixtures(formats_dir: Path) -> None:
    """Write one sound file for each format."""
    bom = _cyclonedx()
    texts = {
        "sarif/valid.sarif": json.dumps(_sarif(), indent=2) + "\n",
        "cyclonedx/valid.json": json.dumps(bom, indent=2) + "\n",
        "cyclonedx-xml/valid.xml": _cyclonedx_xml(bom),
        "spdx/valid.json": json.dumps(_spdx(), indent=2) + "\n",
        "significant-change-list/valid.json": json.dumps(_change_list(), indent=2) + "\n",
        "json-web-key-set/valid.json": json.dumps(_key_set(), indent=2) + "\n",
    }
    for name, text in texts.items():
        path = formats_dir / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8", newline="\n")
