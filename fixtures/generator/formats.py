# SPDX-FileCopyrightText: The Foliolight Contributors
# SPDX-License-Identifier: Apache-2.0
"""Generate synthetic documents for all ten published FedRAMP JSON schemas."""

from __future__ import annotations

import copy
import datetime as dt
import json
import random
from pathlib import Path
from typing import Any

from .common import (
    AGENCIES,
    COMPONENTS,
    DETECTION_SOURCES,
    make_rng,
    person_record,
)
from .schema_check import SchemaRegistry, validate_instance

SCHEMA_DATE = "2026-06-24"
FUTURE_SCHEMA_DATE = "2027-01-15"

FORMAT_SLUGS = (
    "vulnerability-detail-report",
    "accepted-vulnerability-info",
    "historical-ver-activity",
    "security-decision-record",
    "certification-package-overview",
    "ongoing-certification-report",
    "significant-change-notifications",
    "incident-report",
    "advisor-information",
    "assessor-information",
)

DISPOSITIONS = (
    "Fully Mitigated",
    "Partially Mitigated",
    "Remediated",
    "False Positive",
)

SUPPLEMENTARY_NOTES = (
    "Compensating WAF policy applied while upstream runtime upgrade is staged.",
    "Affects isolated staging cluster only; production gateway denies external traffic.",
    "Tracked under quarterly maintenance window; rollback plan tested.",
    "Upstream maintainer confirmed patch scheduled for next minor release.",
    "Temporary egress restriction enforced at boundary firewall.",
)


def _schema_id(slug: str, date: str = SCHEMA_DATE) -> str:
    return f"https://fedramp.gov/schemas/fedramp-{slug}-schema-{date}.json"


def _make_vuln_detail(
    rng: random.Random,
    idx: int,
    prefix: str,
    base_date: dt.datetime,
) -> dict[str, Any]:
    """Create a varied vulnerabilityDetail matching common-definitions."""
    day_offset = (idx * 3 + rng.randint(0, 5)) % 90
    detected_dt = base_date - dt.timedelta(days=day_offset, hours=rng.randint(0, 23))
    comp = COMPONENTS[idx % len(COMPONENTS)]
    source = DETECTION_SOURCES[idx % len(DETECTION_SOURCES)]

    record: dict[str, Any] = {
        "providerTrackingId": f"{prefix}-{idx + 1:04d}",
        "detection": {
            "detectedAt": detected_dt.strftime("%Y-%m-%dT%H:%M:%SZ"),
            "detectionSource": source,
        },
        "vulnerabilityDescription": (
            f"Synthetic dependency exposure on {comp} detected during {source.lower()} run."
        ),
    }

    # Optional fields sometimes absent so dashboards count "Not stated".
    if idx % 7 != 0:
        record["potentialAgencyImpact"] = (
            f"Potential limited impact to {comp} telemetry availability."
        )

    if idx % 6 != 0:
        eval_dt = detected_dt + dt.timedelta(days=rng.randint(1, 5))
        record["evaluationCompletedAt"] = eval_dt.strftime("%Y-%m-%dT%H:%M:%SZ")

    # Internet reachable: true, false, or absent.
    irv_pick = idx % 9
    if irv_pick in (0, 1, 2, 3):
        record["isInternetReachable"] = True
    elif irv_pick in (4, 5, 6, 7):
        record["isInternetReachable"] = False

    # Likely exploitable: true, false, or absent.
    lev_pick = (idx + 2) % 10
    if lev_pick in (0, 1, 2, 3):
        record["isLikelyExploitable"] = True
    elif lev_pick in (4, 5, 6, 7, 8):
        record["isLikelyExploitable"] = False

    # Rating 0..5, or absent (~10% absent).
    if idx % 11 != 0:
        record["currentRating"] = (idx + rng.randint(0, 2)) % 6

    # Final disposition: 4 enum values or omitted (active).
    disp_pick = idx % 8
    if disp_pick < 4:
        record["finalDisposition"] = DISPOSITIONS[disp_pick]
    else:
        # Active finding: optionally include projectedNextReduction.
        if idx % 3 != 0:
            est_dt = base_date + dt.timedelta(days=10 + (idx % 35))
            current = record.get("currentRating", 3)
            record["projectedNextReduction"] = {
                "estimatedAt": est_dt.strftime("%Y-%m-%dT%H:%M:%SZ"),
                "targetRating": max(0, current - 1),
            }

    # Overdue status: true (with required explanation), false, or absent.
    od_pick = idx % 7
    if od_pick == 0:
        record["overdueStatus"] = {
            "isOverdue": True,
            "explanation": "Awaiting coordinated upstream library release and regression verification.",
        }
    elif od_pick in (1, 2, 3, 4, 5):
        record["overdueStatus"] = {"isOverdue": False}

    # PAIN reduction events on some items.
    if idx % 5 == 0:
        red_dt = detected_dt + dt.timedelta(days=7)
        record["painReductionEvents"] = [
            {
                "reducedAt": red_dt.strftime("%Y-%m-%dT%H:%M:%SZ"),
                "rating": max(0, record.get("currentRating", 2)),
            }
        ]
    elif idx % 5 == 1:
        record["painReductionEvents"] = []

    # Free-text supplementaryRiskInformation on roughly a third of items.
    if idx % 3 == 0:
        record["supplementaryRiskInformation"] = SUPPLEMENTARY_NOTES[
            idx % len(SUPPLEMENTARY_NOTES)
        ]

    return record


def build_cpo_body(
    provider: str = "Aster Example Cloud",
    acronym: str = "AEC",
    domain: str = "example.com",
) -> dict[str, Any]:
    sec = person_record(0, domain)
    sales = person_record(7, domain)
    return {
        "serviceIdentification": {
            "fedRampPackageId": f"EX-{acronym}-2026-001",
            "ueiNumber": "EXAMP1234567",
            "providerName": provider,
            "serviceName": f"{provider} Core Service",
            "serviceAcronym": acronym,
            "serviceDescription": (
                f"{provider} Core Service is a synthetic cloud platform created for "
                "offline Foliolight testing."
            ),
            "certificationType": "20x",
            "certificationPath": "Program",
            "certificationClass": "B",
            "website": f"https://{domain}/services/{acronym.lower()}",
            "logo": f"https://{domain}/assets/{acronym.lower()}-logo.png",
        },
        "serviceProperties": {
            "serviceType": ["SaaS", "PaaS"],
            "deploymentModel": "Government Community Cloud",
            "businessCategory": [
                "Cybersecurity & Risk Management",
                "Data Management",
                "Operations Management",
            ],
            "trustCenter": {
                "repositoryType": ["Trust Center", "Assessment Reports"],
                "url": f"https://trust.{domain}/{acronym.lower()}",
                "repositoryDescription": "Synthetic agency review portal for certification artifacts.",
                "authenticationRequired": True,
                "accessRequestInstructions": "Request agency reviewer access through the security contact.",
            },
            "secureConfigurationGuidance": {
                "repositoryType": ["Secure Configuration Guidance"],
                "url": f"https://docs.{domain}/{acronym.lower()}/scg",
                "repositoryDescription": "Public hardening guide for tenant administrators.",
                "authenticationRequired": False,
            },
            "nextOngoingCertificationReportDate": "2027-01-15",
        },
        "contactInformation": [
            {
                "contactType": "Security",
                "contactName": sec["name"],
                "contactEmail": sec["email"],
                "contactPhone": sec["phone"],
            },
            {
                "contactType": "Sales",
                "contactName": sales["name"],
                "contactEmail": sales["email"],
                "contactPhone": sales["phone"],
            },
        ],
        "assessor": {
            "name": "Northwind Example Assessment Services",
            "assessorID": "104200",
        },
        "advisors": [
            {"name": "Summit Example Advisory Group"},
        ],
        "certifiedServices": [
            {
                "serviceName": f"{provider} Core API",
                "serviceDescription": "Primary API plane for tenant workloads.",
                "dateAvailable": "2025-06-01",
            },
            {
                "serviceName": f"{provider} Audit Archive",
                "serviceDescription": "Immutable audit log retention module.",
                "dateAvailable": "2025-09-15",
            },
        ],
        "thirdPartyInformationResources": {
            "certified": [
                {
                    "fedRampCertifiedThirdPartyInformationResource": "EX-INFRA-2025-010",
                    "useCase": "Underlying compute and object storage infrastructure.",
                }
            ],
            "nonCertified": [
                {
                    "name": "Example Status Relay",
                    "provider": "Relay Example Tools",
                    "website": "https://relay.example.net",
                    "useCase": "Public uptime notice board without customer data.",
                }
            ],
        },
    }


def _build_valid_body(slug: str) -> dict[str, Any]:
    rng = make_rng(f"format:{slug}")
    base_dt = dt.datetime(2026, 10, 15, 12, 0, 0, tzinfo=dt.timezone.utc)
    cpo_uri = "https://example.com/packages/aster/certification-package-overview.json"

    if slug == "vulnerability-detail-report":
        vulns = [_make_vuln_detail(rng, i, "EX-VDR", base_dt) for i in range(60)]
        return {
            "certificationPackageOverviewUri": cpo_uri,
            "reportPeriod": {
                "from": "2026-09-01T00:00:00Z",
                "to": "2026-09-30T23:59:59Z",
            },
            "vulnerabilities": vulns,
        }

    if slug == "accepted-vulnerability-info":
        accepted = []
        for i in range(25):
            detail = _make_vuln_detail(rng, i, "EX-AVI", base_dt)
            accepted.append(
                {
                    "vulnerabilityDetail": detail,
                    "acceptanceRationale": (
                        "Risk accepted for synthetic test scope with compensating boundary controls "
                        f"(review ticket EX-RISK-{i + 1:03d})."
                    ),
                }
            )
        return {
            "certificationPackageOverviewUri": cpo_uri,
            "reportPeriod": {
                "from": "2026-09-01T00:00:00Z",
                "to": "2026-09-30T23:59:59Z",
            },
            "acceptedVulnerabilities": accepted,
        }

    if slug == "historical-ver-activity":
        active = [_make_vuln_detail(rng, i, "EX-HVA-ACT", base_dt) for i in range(50)]
        accepted = [
            {
                "vulnerabilityDetail": _make_vuln_detail(rng, i + 100, "EX-HVA-ACC", base_dt),
                "acceptanceRationale": (
                    f"Documented risk acceptance for historical snapshot item {i + 1}."
                ),
            }
            for i in range(20)
        ]
        return {
            "certificationPackageOverviewUri": cpo_uri,
            "generatedAt": "2026-10-15T12:00:00Z",
            "activeVulnerabilities": active,
            "acceptedVulnerabilities": accepted,
        }

    if slug == "security-decision-record":
        families = ["VER", "SCN", "CCM", "IEC", "SDR", "MAS"]
        statuses = ["Implemented", "Partially Implemented", "Not Implemented", None]
        reqs = []
        for idx in range(30):
            fam = families[idx % len(families)]
            req_id = f"{fam}-CSO-{(idx // len(families)) + 1:03d}"
            st = statuses[idx % len(statuses)]
            item: dict[str, Any] = {
                "frrID": req_id,
                "frrImplementation": [
                    f"Synthetic implementation narrative for {req_id} operated by Aster Example Cloud."
                ],
                "frrValidation": []
                if idx % 5 == 0
                else [f"Automated weekly verification confirms {req_id} policy enforcement."],
                "frrAssessment": []
                if idx % 4 == 0
                else [f"Independent assessor sampled evidence for {req_id} with no exceptions."],
            }
            if st is not None:
                item["frrImplementationStatus"] = st
            reqs.append(item)

        return {
            "certificationPackageOverviewUri": cpo_uri,
            "metadata": {
                "version": "2026.10",
                "lastUpdated": "2026-10-15T12:00:00Z",
                "updateSource": "Aster Example Cloud Compliance Automation",
            },
            "portsAndProtocols": [
                {
                    "serviceName": "HTTPS API Gateway",
                    "portNumber": "443",
                    "transportProtocol": "TCP",
                    "encryption": "TLS 1.3",
                    "purpose": "Agency web console and REST API access.",
                },
                {
                    "serviceName": "Internal Telemetry Mesh",
                    "portNumber": "8443-8450",
                    "transportProtocol": "TCP",
                    "encryption": "mTLS",
                    "purpose": "Service-to-service metrics and audit forwarding.",
                },
            ],
            "securityControls": [
                {
                    "controlId": "AC-2",
                    "parameterValues": [
                        {"parameterId": "ac-2_prm_1", "parameterValue": "30 days"}
                    ],
                    "controlImplementationStatus": "Implemented",
                    "controlImplementationDescription": "Centralized identity provisioning and periodic review.",
                },
                {
                    "controlId": "RA-5",
                    "parameterValues": [
                        {"parameterId": "ra-5_prm_1", "parameterValue": "7 days"}
                    ],
                    "controlImplementationStatus": "Partially Implemented",
                    "controlImplementationDescription": "Continuous container scanning active; legacy host migration underway.",
                },
            ],
            "fedRampRequirements": reqs,
            "keySecurityIndicators": [
                {
                    "ksiId": "KSI-CNA-01",
                    "ksiImplementationStatus": "Implemented",
                    "ksiImplementation": ["Immutable container builds deployed from signed manifests."],
                    "ksiValidation": ["Daily admission controller policy checks."],
                    "ksiAssessment": ["Assessor inspected deployment pipeline logs."],
                    "ksiTests": ["Admission signature rejection test"],
                    "ksiEvidence": [
                        {
                            "evidenceType": "Log",
                            "evidenceDescription": "Admission controller summary output.",
                            "evidenceLocation": "https://example.com/evidence/ksi-cna-01.txt",
                            "evidenceText": "Verified 100% signed deployments in Q3 2026.",
                            "lastUpdated": "2026-10-10",
                        }
                    ],
                }
            ],
        }

    if slug == "certification-package-overview":
        return build_cpo_body()

    if slug == "ongoing-certification-report":
        return {
            "certificationPackageOverviewUri": cpo_uri,
            "reportPeriod": {"from": "2026-07-01", "to": "2026-09-30"},
            "certificationDataChanges": [
                "Updated container scanning coverage to include worker nodes.",
                "Rotated external boundary TLS certificates.",
            ],
            "plannedCertificationDataChanges": {
                "planningHorizonThrough": "2027-01-15",
                "changes": [
                    "Expand regional backup verification cadence.",
                    "Introduce automated configuration drift alerts.",
                ],
            },
            "acceptedVulnerabilities": (
                "Two low-impact vulnerabilities remain accepted under documented compensating controls."
            ),
            "transformativeChanges": [
                "Migrated telemetry ingestion to isolated processing subnet."
            ],
            "updatedRecommendations": [
                "Agency administrators should enable phishing-resistant MFA for all users."
            ],
            "activeAgencies": list(AGENCIES[:3]),
            "reportableIncidents": {
                "incidents": [
                    {
                        "summary": "Brief synthetic API rate-limit misconfiguration during maintenance.",
                        "occurredAt": "2026-08-12T04:15:00Z",
                        "resolvedAt": "2026-08-12T05:00:00Z",
                        "incidentLessonsLearned": [
                            "Added pre-deployment canary validation for rate-limit rules."
                        ],
                    }
                ]
            },
        }

    if slug == "significant-change-notifications":
        return {
            "certificationPackageOverviewUri": cpo_uri,
            "assessorName": "Northwind Example Assessment Services",
            "relatedVulnerability": "EX-VDR-0012",
            "changeType": "Adaptive",
            "changeTypeExplanation": (
                "Replaces internal queue transport while preserving boundary and data flow guarantees."
            ),
            "changeDescription": "Upgrade message broker cluster to TLS 1.3 mutual authentication.",
            "reason": "Retire legacy broker release and simplify certificate rotation.",
            "customerImpact": "No agency configuration changes required; brief 5-minute maintenance window.",
            "planAndTimeline": {
                "summary": "Staged rollout across staging and production clusters over three weeks.",
                "plannedStart": "2026-11-01",
                "plannedCompletion": "2026-11-21",
                "milestones": [
                    {
                        "milestoneDescription": "Complete staging validation and load tests",
                        "targetDate": "2026-11-07",
                    },
                    {
                        "milestoneDescription": "Cut over production broker nodes",
                        "targetDate": "2026-11-18",
                    },
                ],
            },
            "impactedControls": ["SC-8", "CM-3", "AU-2"],
            "impactAnalysis": "Low operational risk; full rollback image retained for 14 days.",
        }

    if slug == "incident-report":
        coord = person_record(6, "example.com")
        return {
            "certificationPackageOverviewUri": cpo_uri,
            "reportType": "Final",
            "providerTrackingId": "EX-INC-2026-0042",
            "federalIncidentCoordinator": f"{coord['name']} <{coord['email']}> {coord['phone']}",
            "incidentDescription": (
                "Synthetic misconfigured webhook relay exposed non-sensitive status metadata "
                "to an authenticated test tenant."
            ),
            "timeline": {
                "startedAt": "2026-09-10T10:00:00Z",
                "detectedAt": "2026-09-10T10:25:00Z",
                "detectionSource": "Automated Anomaly Alert",
                "evaluationCompletedAt": "2026-09-10T11:30:00Z",
                "milestones": [
                    {
                        "occurredAt": "2026-09-10T10:40:00Z",
                        "milestoneDescription": "Disabled affected webhook route and rotated token.",
                    },
                    {
                        "occurredAt": "2026-09-10T14:00:00Z",
                        "milestoneDescription": "Deployed tenant isolation regression check.",
                    },
                ],
            },
            "potentialImpact": {
                "historicalRating": [2, 1],
                "currentRating": 0,
                "evaluationNotes": "Containment completed within 40 minutes; no customer data modified.",
            },
            "functionalImpact": "Minimal temporary delay in webhook delivery notifications.",
            "recoveryPlan": "Webhook queue drained after verification of tenant scoping filter.",
            "affectedAgencies": [AGENCIES[0]],
            "observedActivity": "Automated health probe triggered duplicate status payload.",
            "indicatorsOfCompromise": ["192.0.2.44"],
            "relatedCveIds": ["CVE-2026-0001"],
            "rootCause": "Missing tenant filter predicate in canary route configuration.",
            "responseAndRecoveryActivities": "Revoked canary route, audited logs, added unit test.",
            "resolvedAt": "2026-09-10T15:00:00Z",
        }

    if slug == "advisor-information":
        poc = person_record(9, "example.org")
        return {
            "advisorName": "Summit Example Advisory Group",
            "logo": "https://example.org/assets/summit-advisor-logo.svg",
            "a2laId": "EX-ADV-0001",
            "serviceDescription": (
                "Synthetic advisory organization assisting cloud providers with package readiness."
            ),
            "contactInformation": {
                "pointOfContactName": poc["name"],
                "jobTitle": poc["title"],
                "email": poc["email"],
                "phone": poc["phone"],
                "companyWebsite": "https://example.org/advisory",
            },
            "servicesOffered": [
                {
                    "serviceName": "Readiness Advisory",
                    "serviceDescription": "Gap analysis and architecture review prior to assessment.",
                },
                {
                    "serviceName": "Continuous Monitoring Advisory",
                    "serviceDescription": "Automation design for monthly reporting workflows.",
                },
            ],
        }

    if slug == "assessor-information":
        poc = person_record(8, "example.net")
        return {
            "assessorName": "Northwind Example Assessment Services",
            "logo": "https://example.net/assets/northwind-assessor-logo.png",
            "a2laId": "4421.01",
            "a2laAccreditationDate": "2024-03-15",
            "serviceDescription": (
                "Synthetic independent assessment organization performing verification and testing."
            ),
            "contactInformation": {
                "pointOfContactName": poc["name"],
                "jobTitle": poc["title"],
                "email": poc["email"],
                "phone": poc["phone"],
                "companyWebsite": "https://example.net/assessment",
            },
            "servicesOffered": [
                {
                    "serviceName": "Initial Certification Assessment",
                    "serviceDescription": "Full independent verification of cloud service offerings.",
                },
                {
                    "serviceName": "Annual Assessment",
                    "serviceDescription": "Recurring independent assessment of core security controls.",
                },
            ],
            "foundedDate": "2018-05-01",
            "cyberFrameworks": ["NIST SP 800-53", "ISO/IEC 27001", "OSCAL 1.1.2"],
        }

    raise ValueError(f"unknown format slug: {slug}")


# For each format: (required root field to omit in missing-field.json,
#                   required root field and invalid-type value for wrong-type.json).
VARIANT_MUTATIONS: dict[str, tuple[str, str, Any]] = {
    "vulnerability-detail-report": ("reportPeriod", "reportPeriod", "2026-09"),
    "accepted-vulnerability-info": ("reportPeriod", "reportPeriod", "2026-09"),
    "historical-ver-activity": ("generatedAt", "generatedAt", 1760529600),
    "security-decision-record": (
        "certificationPackageOverviewUri",
        "certificationPackageOverviewUri",
        12345,
    ),
    "certification-package-overview": ("contactInformation", "serviceProperties", "invalid"),
    "ongoing-certification-report": ("activeAgencies", "reportPeriod", "2026-Q3"),
    "significant-change-notifications": (
        "changeDescription",
        "certificationPackageOverviewUri",
        99999,
    ),
    "incident-report": ("providerTrackingId", "certificationPackageOverviewUri", False),
    "advisor-information": ("servicesOffered", "servicesOffered", "advisory"),
    "assessor-information": ("a2laAccreditationDate", "servicesOffered", "assessment"),
}


def _dump_json(obj: Any) -> str:
    return json.dumps(obj, indent=2, ensure_ascii=False) + "\n"


def generate_format_fixtures(formats_dir: Path, structure_dir: Path) -> None:
    """Generate all 10 published format fixture sets plus tie cases, and validate them."""
    registry = SchemaRegistry(structure_dir)

    for slug in FORMAT_SLUGS:
        schema = registry.by_slug[slug]
        schema_id = schema["$id"]
        assert schema_id == _schema_id(slug)

        out_dir = formats_dir / slug
        out_dir.mkdir(parents=True, exist_ok=True)

        body = _build_valid_body(slug)

        # 1. valid.json (with $schema equal to schema's $id)
        valid_doc = {"$schema": schema_id, **body}
        errs = validate_instance(valid_doc, schema, registry)
        if errs:
            raise AssertionError(f"{slug}/valid.json failed validation: {errs}")
        (out_dir / "valid.json").write_text(_dump_json(valid_doc), encoding="utf-8")

        # 2. no-schema.json (same valid content without $schema)
        no_schema_doc = copy.deepcopy(body)
        errs = validate_instance(no_schema_doc, schema, registry)
        if errs:
            raise AssertionError(f"{slug}/no-schema.json failed validation: {errs}")
        (out_dir / "no-schema.json").write_text(_dump_json(no_schema_doc), encoding="utf-8")

        # 3. missing-field.json (omits one required root field)
        omit_key, wrong_key, wrong_val = VARIANT_MUTATIONS[slug]
        missing_doc = copy.deepcopy(body)
        del missing_doc[omit_key]
        missing_errs = validate_instance(missing_doc, schema, registry)
        if not any("missing required property" in e for e in missing_errs):
            raise AssertionError(f"{slug}/missing-field.json did not trigger missing-field error")
        (out_dir / "missing-field.json").write_text(_dump_json(missing_doc), encoding="utf-8")

        # 4. wrong-type.json (wrong JSON type on a required root field)
        wrong_doc = copy.deepcopy(body)
        wrong_doc[wrong_key] = wrong_val
        wrong_errs = validate_instance(wrong_doc, schema, registry)
        if not any("expected type" in e for e in wrong_errs):
            raise AssertionError(f"{slug}/wrong-type.json did not trigger type error")
        (out_dir / "wrong-type.json").write_text(_dump_json(wrong_doc), encoding="utf-8")

        # 5. extra-field.json (valid content plus unexpected extra root fields)
        extra_doc = copy.deepcopy(valid_doc)
        extra_doc["xExampleExtraField"] = "synthetic-extra-value"
        extra_doc["xExampleNotes"] = ["Added to test extra-field detection."]
        errs = validate_instance(extra_doc, schema, registry)
        if errs:
            raise AssertionError(f"{slug}/extra-field.json failed validation: {errs}")
        (out_dir / "extra-field.json").write_text(_dump_json(extra_doc), encoding="utf-8")

        # 6. future-version.json ($schema date newer than bundled 2026-06-24)
        future_doc = {"$schema": _schema_id(slug, FUTURE_SCHEMA_DATE), **copy.deepcopy(body)}
        errs = validate_instance(future_doc, schema, registry)
        if errs:
            raise AssertionError(f"{slug}/future-version.json failed validation: {errs}")
        (out_dir / "future-version.json").write_text(_dump_json(future_doc), encoding="utf-8")

    # Tie cases under fixtures/formats/ties/
    ties_dir = formats_dir / "ties"
    ties_dir.mkdir(parents=True, exist_ok=True)

    vdr_body = _build_valid_body("vulnerability-detail-report")
    avi_body = _build_valid_body("accepted-vulnerability-info")
    advisor_body = _build_valid_body("advisor-information")
    assessor_body = _build_valid_body("assessor-information")
    scn_body = _build_valid_body("significant-change-notifications")
    inc_body = _build_valid_body("incident-report")

    tie_files: dict[str, tuple[dict[str, Any], list[str], str]] = {
        "vdr-vs-avi-tie.json": (
            {
                "certificationPackageOverviewUri": vdr_body["certificationPackageOverviewUri"],
                "reportPeriod": vdr_body["reportPeriod"],
                "vulnerabilities": vdr_body["vulnerabilities"][:3],
                "acceptedVulnerabilities": avi_body["acceptedVulnerabilities"][:3],
            },
            ["vulnerability-detail-report", "accepted-vulnerability-info"],
            "Satisfies all required root fields of both Vulnerability Detail Report and Accepted Vulnerabilities.",
        ),
        "advisor-vs-assessor-tie.json": (
            {
                "advisorName": advisor_body["advisorName"],
                "assessorName": assessor_body["assessorName"],
                "logo": assessor_body["logo"],
                "a2laId": assessor_body["a2laId"],
                "a2laAccreditationDate": assessor_body["a2laAccreditationDate"],
                "serviceDescription": assessor_body["serviceDescription"],
                "contactInformation": assessor_body["contactInformation"],
                "servicesOffered": assessor_body["servicesOffered"],
            },
            ["advisor-information", "assessor-information"],
            "Satisfies all required root fields of both Advisor Information and Assessor Information.",
        ),
        "scn-vs-incident-tie.json": (
            {
                "certificationPackageOverviewUri": scn_body["certificationPackageOverviewUri"],
                "changeType": scn_body["changeType"],
                "changeDescription": scn_body["changeDescription"],
                "reportType": inc_body["reportType"],
                "providerTrackingId": inc_body["providerTrackingId"],
                "resolvedAt": inc_body["resolvedAt"],
            },
            ["significant-change-notifications", "incident-report"],
            "Satisfies all required root fields of both Significant Change Notification and Incident Report.",
        ),
        "shared-header-only-tie.json": (
            {
                "certificationPackageOverviewUri": vdr_body["certificationPackageOverviewUri"],
                "reportPeriod": vdr_body["reportPeriod"],
            },
            [],
            "Only shared header fields present; must not decisively match any format alone.",
        ),
        "avi-vs-hva-partial-tie.json": (
            {
                "certificationPackageOverviewUri": avi_body["certificationPackageOverviewUri"],
                "acceptedVulnerabilities": avi_body["acceptedVulnerabilities"][:2],
            },
            ["accepted-vulnerability-info"],
            "acceptedVulnerabilities is a list in both AVI and HVA, but AVI is closer (2 of 3 required fields, not 2 of 4). Must be shown as a likely match with a missing field.",
        ),
    }

    expected_ties = []
    for filename, (doc, formats, reason) in tie_files.items():
        (ties_dir / filename).write_text(_dump_json(doc), encoding="utf-8")
        expected_ties.append(
            {
                "file": filename,
                "tiedFormats": formats,
                "expectedStatus": {0: "ambiguous_or_unrecognized", 1: "likely"}.get(
                    len(formats), "tie"
                ),
                "reason": reason,
            }
        )
    (ties_dir / "expected.json").write_text(
        _dump_json({"cases": expected_ties}), encoding="utf-8"
    )


def generate_late_key_file(target_path: Path, structure_dir: Path) -> None:
    """Generate a valid VDR JSON (no $schema) whose deciding key appears after > 5 MB."""
    target_path.parent.mkdir(parents=True, exist_ok=True)
    rng = make_rng("late-key-vdr")
    base_dt = dt.datetime(2026, 10, 15, 12, 0, 0, tzinfo=dt.timezone.utc)
    vulns = [_make_vuln_detail(rng, i, "EX-LATE", base_dt) for i in range(5)]

    # Build > 5.2 MB deterministic padding placed before "vulnerabilities".
    chunk = "Synthetic padding record for late-root-key streaming scan verification. "
    padding_entry = chunk * 16  # ~1,120 bytes per array element
    padding_list = [padding_entry for _ in range(5000)]  # ~5.6 MB

    doc = {
        "certificationPackageOverviewUri": "https://example.com/packages/aster/cpo.json",
        "reportPeriod": {
            "from": "2026-09-01T00:00:00Z",
            "to": "2026-09-30T23:59:59Z",
        },
        "xPaddingBeforeDecidingKey": padding_list,
        "vulnerabilities": vulns,
    }

    registry = SchemaRegistry(structure_dir)
    schema = registry.by_slug["vulnerability-detail-report"]
    errs = validate_instance(doc, schema, registry)
    if errs:
        raise AssertionError(f"late-key document failed VDR schema validation: {errs}")

    text = json.dumps(doc, ensure_ascii=False) + "\n"
    key_offset = text.find('"vulnerabilities"')
    if key_offset <= 5 * 1024 * 1024:
        raise AssertionError(f"deciding key offset {key_offset} is not > 5 MB")
    target_path.write_text(text, encoding="utf-8")
