# SPDX-FileCopyrightText: The Foliolight Contributors
# SPDX-License-Identifier: Apache-2.0
"""Shared deterministic synthetic data helpers for fixture generation."""

from __future__ import annotations

import base64
import datetime as dt
import io
import random
import struct
import zipfile
import zlib

DEFAULT_SEED = 20261222

EXAMPLE_DOMAINS = ("example.com", "example.org", "example.net")

DOC_IPV4_PREFIXES = ("192.0.2", "198.51.100", "203.0.113")

FICTIONAL_PEOPLE = (
    ("Avery", "Example-Chen", "Security Lead"),
    ("Jordan", "Example-Patel", "Compliance Manager"),
    ("Morgan", "Example-Rivera", "Cloud Architect"),
    ("Riley", "Example-Okafor", "Vulnerability Analyst"),
    ("Casey", "Example-Lindholm", "Assessment Coordinator"),
    ("Taylor", "Example-Nakamura", "Platform Engineer"),
    ("Quinn", "Example-Bauer", "Incident Coordinator"),
    ("Skyler", "Example-Santos", "Account Representative"),
    ("Drew", "Example-Kowalski", "Assessor Lead"),
    ("Harper", "Example-Alvarez", "Risk Advisor"),
    ("Rowan", "Example-Mensah", "Site Reliability Lead"),
    ("Emerson", "Example-Brooks", "System Owner"),
)

DETECTION_SOURCES = (
    "Container Image Scanner",
    "Host Vulnerability Scanner",
    "Dynamic Application Scanner",
    "Dependency Audit",
    "Penetration Test",
    "Bug Bounty",
)

COMPONENTS = (
    "api-gateway",
    "auth-broker",
    "batch-worker",
    "config-service",
    "data-ingest",
    "edge-proxy",
    "log-collector",
    "metrics-store",
    "policy-engine",
    "report-builder",
)

AGENCIES = (
    "Example Federal Transit Agency",
    "Example National Weather Office",
    "Example General Records Bureau",
    "Example Civil Aviation Service",
    "Example Maritime Safety Administration",
)


def make_rng(salt: str, seed: int = DEFAULT_SEED) -> random.Random:
    """Create an isolated deterministic RNG seeded from DEFAULT_SEED + salt."""
    h = zlib.crc32(salt.encode("utf-8")) & 0xFFFFFFFF
    return random.Random((seed << 32) | h)


def det_uuid(rng: random.Random) -> str:
    """Generate a deterministic RFC 4122 version 4 UUID string."""
    b = bytearray(rng.getrandbits(8) for _ in range(16))
    b[6] = (b[6] & 0x0F) | 0x40
    b[8] = (b[8] & 0x3F) | 0x80
    hx = b.hex()
    return f"{hx[0:8]}-{hx[8:12]}-{hx[12:16]}-{hx[16:20]}-{hx[20:32]}"


def person_record(idx: int, domain: str = "example.com") -> dict[str, str]:
    """Return a deterministic fictional contact record."""
    first, last, title = FICTIONAL_PEOPLE[idx % len(FICTIONAL_PEOPLE)]
    slug = f"{first.lower()}.{last.lower()}"
    phone_suffix = 100 + (idx % 100)
    return {
        "name": f"{first} {last}",
        "title": title,
        "email": f"{slug}@{domain}",
        "phone": f"202-555-0{phone_suffix:03d}",
    }


def doc_ipv4(rng: random.Random) -> str:
    """Return an IPv4 address from RFC 5737 documentation ranges."""
    prefix = rng.choice(DOC_IPV4_PREFIXES)
    host = rng.randint(1, 254)
    return f"{prefix}.{host}"


def doc_ipv6(rng: random.Random) -> str:
    """Return an IPv6 address from RFC 3849 2001:db8::/32."""
    return f"2001:db8:{rng.randint(1, 0xFFFF):x}::{rng.randint(1, 0xFFFF):x}"


def make_png_bytes(width: int, height: int, rgb: tuple[int, int, int]) -> bytes:
    """Create a minimal deterministic valid RGB PNG using stdlib zlib."""
    r, g, b = rgb
    row = b"\x00" + bytes([r, g, b]) * width
    raw = row * height

    def chunk(tag: bytes, payload: bytes) -> bytes:
        crc = zlib.crc32(tag + payload) & 0xFFFFFFFF
        return struct.pack(">I", len(payload)) + tag + payload + struct.pack(">I", crc)

    ihdr = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    idat = zlib.compress(raw, level=9)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", idat)
        + chunk(b"IEND", b"")
    )


def make_svg_bytes(title: str, subtitle: str) -> bytes:
    """Create a clean, script-free SVG diagram."""
    svg = (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<svg xmlns="http://www.w3.org/2000/svg" width="320" height="120" '
        'viewBox="0 0 320 120">\n'
        f"  <title>{title}</title>\n"
        '  <rect x="8" y="8" width="304" height="104" rx="8" '
        'fill="#f8fafc" stroke="#334155" stroke-width="2"/>\n'
        '  <rect x="24" y="36" width="110" height="48" rx="4" '
        'fill="#e2e8f0" stroke="#475569"/>\n'
        '  <rect x="186" y="36" width="110" height="48" rx="4" '
        'fill="#e2e8f0" stroke="#475569"/>\n'
        '  <line x1="134" y1="60" x2="186" y2="60" stroke="#475569" stroke-width="2"/>\n'
        '  <text x="160" y="26" text-anchor="middle" font-family="sans-serif" '
        f'font-size="12" fill="#0f172a">{title}</text>\n'
        '  <text x="160" y="102" text-anchor="middle" font-family="sans-serif" '
        f'font-size="10" fill="#475569">{subtitle}</text>\n'
        "</svg>\n"
    )
    return svg.encode("utf-8")


def make_pdf_bytes(title: str, body_line: str) -> bytes:
    """Create a minimal deterministic valid PDF 1.4 placeholder."""
    safe_title = title.replace("(", "[").replace(")", "]")
    safe_body = body_line.replace("(", "[").replace(")", "]")
    stream = (
        f"BT /F1 14 Tf 50 740 Td ({safe_title}) Tj "
        f"0 -24 Td /F1 11 Tf ({safe_body}) Tj ET\n"
    ).encode("ascii")

    objects = [
        b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n",
        b"2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n",
        (
            b"3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] "
            b"/Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>\nendobj\n"
        ),
        b"4 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n",
        (
            f"5 0 obj\n<< /Length {len(stream)} >>\nstream\n".encode("ascii")
            + stream
            + b"endstream\nendobj\n"
        ),
    ]

    buf = io.BytesIO()
    buf.write(b"%PDF-1.4\n")
    offsets: list[int] = [0]
    for obj in objects:
        offsets.append(buf.tell())
        buf.write(obj)
    xref_pos = buf.tell()
    buf.write(f"xref\n0 {len(objects) + 1}\n".encode("ascii"))
    buf.write(b"0000000000 65535 f \n")
    for off in offsets[1:]:
        buf.write(f"{off:010d} 00000 n \n".encode("ascii"))
    buf.write(
        (
            f"trailer\n<< /Size {len(objects) + 1} /Root 1 0 R >>\n"
            f"startxref\n{xref_pos}\n%%EOF\n"
        ).encode("ascii")
    )
    return buf.getvalue()


def make_deterministic_zip(entries: list[tuple[str, bytes]]) -> bytes:
    """Create a deterministic ZIP archive with fixed timestamps and permissions."""
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=6) as zf:
        for name, data in entries:
            zi = zipfile.ZipInfo(name, date_time=(2026, 10, 15, 12, 0, 0))
            zi.compress_type = zipfile.ZIP_DEFLATED
            zi.external_attr = 0o644 << 16
            zf.writestr(zi, data)
    return buf.getvalue()


def make_docx_bytes(title: str, paragraph: str) -> bytes:
    """Create a minimal deterministic valid OOXML DOCX placeholder."""
    content_types = (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">\n'
        '  <Default Extension="rels" '
        'ContentType="application/vnd.openxmlformats-package.relationships+xml"/>\n'
        '  <Default Extension="xml" ContentType="application/xml"/>\n'
        '  <Override PartName="/word/document.xml" '
        'ContentType="application/vnd.openxmlformats-officedocument.'
        'wordprocessingml.document.main+xml"/>\n'
        "</Types>\n"
    ).encode("utf-8")
    rels = (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">\n'
        '  <Relationship Id="rId1" '
        'Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" '
        'Target="word/document.xml"/>\n'
        "</Relationships>\n"
    ).encode("utf-8")
    document = (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">\n'
        "  <w:body>\n"
        f"    <w:p><w:r><w:t>{title}</w:t></w:r></w:p>\n"
        f"    <w:p><w:r><w:t>{paragraph}</w:t></w:r></w:p>\n"
        "  </w:body>\n"
        "</w:document>\n"
    ).encode("utf-8")
    return make_deterministic_zip(
        [
            ("[Content_Types].xml", content_types),
            ("_rels/.rels", rels),
            ("word/document.xml", document),
        ]
    )


def b64_str(data: bytes) -> str:
    return base64.b64encode(data).decode("ascii")


def iso_to_unix(iso_utc: str) -> int:
    parsed = dt.datetime.strptime(iso_utc, "%Y-%m-%dT%H:%M:%SZ").replace(
        tzinfo=dt.timezone.utc
    )
    return int(parsed.timestamp())
