# SPDX-FileCopyrightText: The Foliolight Contributors
# SPDX-License-Identifier: Apache-2.0
"""Collect small files from the fixtures and packs to start fuzzing from."""

import json
import shutil
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
MOST = 64 * 1024
PATHS = ["/a", "/*", "/a/*/b", '/"Due Date"', "//b", "/a[b='1']", "/a[0]", "/@id", "a/b", "../b"]
TEXTS = [
    "../SAR/report.pdf", "..\\..\\calc.exe", "\\\\host\\share\\x.pdf", "file://host/x", "C:\\x.exe",
    "report.pdf.exe", "report.pdf.", "CON", "a.txt:b", "#part", "https://example.com/a", "a%20b.pdf",
    "2026-10-01", "2026-10-01T10:00:00Z", "2026-10-01T10:00:00.123+05:30", "2024-02-29",
]


SCHEMA = b"""<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns="urn:t" targetNamespace="urn:t">
<xs:element name="list" type="list"/>
<xs:complexType name="list"><xs:sequence>
<xs:element name="title" type="Word"/><xs:element name="item" type="item" minOccurs="0" maxOccurs="unbounded"/>
<xs:group ref="end" minOccurs="0"/></xs:sequence><xs:attribute name="id" type="xs:string" use="required"/></xs:complexType>
<xs:complexType name="item"><xs:complexContent><xs:extension base="named"><xs:choice>
<xs:element name="n" type="xs:nonNegativeInteger"/><xs:element name="when" type="xs:dateTime"/>
<xs:element name="at" type="xs:anyURI"/><xs:element name="data" type="xs:base64Binary"/></xs:choice>
</xs:extension></xs:complexContent></xs:complexType>
<xs:complexType name="named"><xs:sequence><xs:element name="name" type="xs:string"/></xs:sequence></xs:complexType>
<xs:complexType name="prose" mixed="true"><xs:choice minOccurs="0" maxOccurs="unbounded">
<xs:element name="b" type="prose"/></xs:choice></xs:complexType>
<xs:group name="end"><xs:sequence><xs:element name="note" type="prose"/></xs:sequence></xs:group>
<xs:simpleType name="Word"><xs:restriction base="xs:token"><xs:pattern value="\\p{L}+"/>
<xs:enumeration value="a"/></xs:restriction></xs:simpleType>
</xs:schema>"""
DOCUMENT = b"""<list xmlns="urn:t" id="A"><title>a</title>
<item><name>x</name><n>1</n></item><item><name>y</name><when>2026-10-01T10:00:00Z</when></item>
<note>text <b>bold</b> more</note></list>"""


def main(out: Path) -> None:
    shutil.rmtree(out, ignore_errors=True)
    kept: dict[str, list[bytes]] = {k: [] for k in ("json", "xml", "yaml", "csv", "view", "pack", "comments", "archive", "xsd")}
    for folder in ("fixtures", "packs"):
        for path in sorted((ROOT / folder).rglob("*")):
            if "generated" in path.parts or not path.is_file() or path.stat().st_size > MOST:
                continue
            kind = {".yml": "yaml"}.get(path.suffix, path.suffix[1:])
            data = path.read_bytes()
            if kind in ("json", "xml", "yaml", "csv"):
                kept[kind].append(data)
            if kind in ("zip", "xlsx", "docx"):
                kept["archive"].append(data)
            if ".view." in path.name:
                kept["view"].append(data)
            if b"foliolight/comments" in data or path.name.startswith("sidecar"):
                kept["comments"].append(data)
    for manifest in sorted((ROOT / "packs").rglob("pack.yaml")):
        parts = []
        for path in sorted(manifest.parent.rglob("*")):
            if path.is_file() and path.suffix in (".yaml", ".json") and path.stat().st_size < MOST:
                name = path.relative_to(manifest.parent).as_posix()
                parts.append(b"== " + name.encode() + b"\n" + path.read_bytes() + b"\n")
        kept["pack"].append(b"".join(parts[:8]))
    kept["xsd"] = [SCHEMA + b"\n== doc\n" + DOCUMENT]
    sample = json.dumps({"a": [{"b": 1, "id": "x"}], "Due Date": "2026-10-01"}).encode()
    kept["path"] = [p.encode() + b"\n" + sample for p in PATHS]
    kept["text"] = [t.encode() for t in TEXTS]
    for kind, files in kept.items():
        (out / kind).mkdir(parents=True)
        for i, data in enumerate(files):
            (out / kind / f"{i:04}").write_bytes(data)
    print("seeds:", ", ".join(f"{k} {len(v)}" for k, v in kept.items()))


if __name__ == "__main__":
    main(Path(sys.argv[1]))
