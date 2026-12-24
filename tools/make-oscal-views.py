#!/usr/bin/env python3
# SPDX-FileCopyrightText: The Foliolight Contributors
# SPDX-License-Identifier: Apache-2.0
"""Write the bundled OSCAL views from the short files in tools/oscal-views.

OSCAL uses other names in XML than in JSON and YAML, so each model has two
views. Both come from one file here, so they cannot drift apart.

  tools/make-oscal-views.py            Write packs/bundled/oscal.
  tools/make-oscal-views.py --check    Fail if what is there is out of date.
  tools/make-oscal-views.py --fetch    Download the published JSON and XML schemas.
"""

import hashlib
import json
import re
import sys
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SOURCE = Path(__file__).resolve().parent / "oscal-views"
PACK = ROOT / "packs" / "bundled" / "oscal"
VERSION = "1.1.3"
RELEASE = f"https://github.com/usnistgov/OSCAL/releases/download/v{VERSION}"
# The view, and the name of the published schema for it.
MODELS = {
    "ssp": "ssp",
    "poam": "poam",
    "assessment-results": "assessment-results",
    "assessment-plan": "assessment-plan",
    "catalog": "catalog",
    "profile": "profile",
    "component-definition": "component",
}
# REUSE-IgnoreStart
HEADER = """# SPDX-FileCopyrightText: The Foliolight Contributors
# SPDX-License-Identifier: Apache-2.0
# Written by tools/make-oscal-views.py. Do not edit by hand.
"""
# REUSE-IgnoreEnd

# Lists whose XML element is not simply the name without its last letter.
SINGULAR = {
    "parties": "party",
    "responsible-parties": "responsible-party",
    "capabilities": "capability",
    "activities": "activity",
    "associated-activities": "associated-activity",
    "email-addresses": "email-address",
    "props": "prop",
    "incorporates-components": "incorporates-component",
    # XML has other words for these.
    "remediations": "response",
    "related-risks": "associated-risk",
}
# Values that XML writes as attributes.
ATTRIBUTES = set(
    "uuid id href rel ns class type control-id component-uuid role-id state reason "
    "statement-id target-id media-type filename observation-uuid risk-uuid "
    "finding-uuid subject-uuid activity-uuid param-id by-id source start end date".split()
)
# Except for these, by the name just above them.
ELEMENTS = {("results", "start"), ("results", "end")}
# Values that are the whole text of their element.
WHOLE = {("system-ids", "id"), ("telephone-numbers", "number"), ("document-ids", "identifier")}


def xml_path(path: str) -> str:
    """The same place in an OSCAL XML file."""
    absolute = path.startswith("/")
    steps = path.strip("/").split("/")
    out = []
    above = ""
    i = 0
    while i < len(steps):
        name, _, rest = steps[i].partition("[")
        last = i == len(steps) - 1
        many = bool(rest) or (not last and steps[i + 1] == "*")
        if (above, name) in WHOLE:
            break
        # The text of a part is its content, which can hold more than paragraphs.
        if steps[i:] == ["**", "prose"] or (steps[i:] == ["prose"] and len(steps) > 3):
            break
        if many:
            one = SINGULAR.get(name, name.removesuffix("s"))
            # A profile selects with a wrapper that the other models lack.
            if name == "include-controls" and "with-ids" in steps:
                one = name
            out.append(one + (f"[@{rest}" if rest else ""))
            i += 1 if rest else 2
        elif name == "prose":
            out.append("p")
            i += 1
        elif (name in ATTRIBUTES and (above, name) not in ELEMENTS) or (
            above in ("props", "parts") and name in ("name", "value")
        ):
            out.append(f"@{name}")
            i += 1
        else:
            out.append(name)
            i += 1
        above = name
    return ("/" if absolute else "") + "/".join(out)


def for_xml(text: str, model: str) -> str:
    def swap(found: re.Match[str]) -> str:
        path = found[2].strip('"')
        # Dataset paths start below their source, so give that name back.
        steps = path.split("/")
        if not path.startswith("/") and swap.above:
            path = xml_path("/".join([swap.above, "*", *steps])).partition("/")[2] or "."
        else:
            path = xml_path(path)
        return f'{found[1]}: "{path}"'

    swap.above = ""
    out = []
    for line in text.splitlines():
        # The text of an element already begins with what such a line shows.
        if line.endswith("# not in XML"):
            continue
        # In what follows, paths are inside one of these.
        source = re.match(r'\s+source: "?([^"\s]+)', line)
        if source:
            names = [s for s in source[1].split("/") if s != "*"]
            swap.above = names[-1]
        dataset = re.match(r"\s+dataset: (\S+)", line)
        if dataset:
            found = re.search(rf"- id: {dataset[1]}\n.*?\n    source: (\S+)", text, re.DOTALL)
            swap.above = [s for s in found[1].split("/") if s != "*"][-1]
        if re.match(r"\s+- \{ path: /", line):
            swap.above = ""
        out.append(re.sub(r'\b(path|source): ("[^"]*"|[^\s,}]+)', swap, line))
    return "\n".join(out) + "\n"


def below(schema: dict, node: dict) -> list[dict]:
    """A schema node, and the nodes it stands for."""
    if "$ref" in node:
        return below(schema, schema["definitions"][node["$ref"].rpartition("/")[2]])
    inner = [n for way in ("anyOf", "oneOf", "allOf") for n in node.get(way, [])]
    return [node] + [n for one in inner for n in below(schema, one)]


def follow(schema: dict, nodes: list[dict], steps: list[str]) -> list[dict]:
    """The schema nodes a path can lead to."""
    for i, step in enumerate(steps):
        name = step.partition("[")[0]
        nodes = [n for node in nodes for n in below(schema, node)]
        if name == "**":
            for _ in range(8):
                found = follow(schema, nodes, steps[i + 1 :])
                if found:
                    return found
                inner = [v for n in nodes for v in [*n.get("properties", {}).values(), n.get("items")] if v]
                nodes = [n for node in inner for n in below(schema, node)]
            return []
        if name == "*":
            nodes = [n["items"] for n in nodes if "items" in n]
        elif name != ".":
            nodes = [n["properties"][name] for n in nodes if name in n.get("properties", {})]
        if "[" in step:
            nodes = [n["items"] for m in nodes for n in below(schema, m) if "items" in n]
    return nodes


def unknown_paths(name: str, text: str) -> list[str]:
    """Paths of a JSON view that lead nowhere in the published schema."""
    file = PACK / "structure" / f"oscal_{MODELS[name]}_schema.json"
    schema = json.loads(file.read_text(encoding="utf-8"))
    top = [schema]
    sources = {}
    dataset = ""
    start = top
    wrong = []
    for line in text.splitlines():
        if line == "pages:":
            dataset = ""
        if found := re.match(r"  - id: (\S+)", line):
            dataset = found[1]
        if found := re.match(r"\s+dataset: (\S+)", line):
            start = sources[found[1]]
        for key, path in re.findall(r'\b(path|source): ("[^"]*"|[^\s,}]+)', line):
            path = path.strip('"')
            steps = path.strip("/").split("/")
            nodes = follow(schema, top if path.startswith("/") else start, steps)
            if not nodes:
                wrong.append(path)
            if key == "source":
                start = sources[dataset] = nodes
    return wrong


def body(path: Path) -> str:
    """A source file without the comments at its top."""
    lines = path.read_text(encoding="utf-8").splitlines(keepends=True)
    while lines[0].startswith("#"):
        lines.pop(0)
    return "".join(lines)


def view(name: str, xml: bool) -> str:
    text = body(SOURCE / f"{name}.yaml")
    head, _, rest = text.partition("datasets:\n")
    about = dict(re.findall(r"^(\w+):[ ]?(.*)$", head, re.MULTILINE))
    summary = re.search(r"^summary:\n(.*?)^fit:", head, re.MULTILINE | re.DOTALL)[1]
    datasets, _, pages = rest.partition("pages:\n")
    if "base" in about:
        lists, _, tables = body(SOURCE / "findings.yaml").partition("=====\n")
        datasets = datasets.replace("  FINDINGS\n", lists.replace("BASE", about["base"]))
        pages = pages.replace("  FINDINGS\n", tables)
    # OSCAL lets almost anything carry properties, so every record shows its own.
    pages = re.sub(
        r"^( +)- \{ path: uuid, label: UUID",
        lambda m: f'{m[1]}- {{ path: "props/*", label: Properties }}\n{m[0]}',
        pages + body(SOURCE / "shared.yaml"),
        flags=re.MULTILINE,
    )
    needed = ["/ROOT/metadata"] + ([about["fit"]] if about["fit"] else [])
    made = (
        "display:\n  title: /ROOT/metadata/title\n  summary:\n"
        + summary
        + "    - { path: /ROOT/metadata/version, label: Version }\n"
        + "    - { path: /ROOT/metadata/last-modified, label: Last changed, format: datetime }\n"
        + "datasets:\n"
        + datasets
        + "  - id: resources\n    label: Attachments\n"
        + "    source: /ROOT/back-matter/resources/*\n    key: title\n    fields:\n"
        + "      title: { path: title, label: Title }\n"
        + "      embedded: { path: base64/filename, label: Embedded file }\n"
        + '      links: { path: "rlinks/*", label: Linked files, type: count }\n'
        + "      description: { path: description, label: Description }\n"
        + "pages:\n"
        + pages
    )
    fit = "fit:\n  required:\n"
    for path in needed:
        # A list has no element of its own in XML.
        listed = path.split("/")[-1] in ("poam-items", "results", "imports")
        if xml:
            path = xml_path(path + "/*") if listed else xml_path(path)
        fit += f"    - {{ path: {path} }}\n"
    # Nearly everything else is optional in OSCAL, so its absence is no news.
    fit += "  expected: []\n"
    if xml:
        made = for_xml(made, about["model"])
    if "control" in about:
        field = "prop[@name=control-id]/@value" if xml else about["control"]
        fit += (
            "links:\n  crossDocument:\n    - id: control-in-ssp\n"
            + "      label: Open in the system security plan\n"
            + f'      field: "{field}"\n'
            + "      target: { documentType: SSP, version: current, idKind: oscal-control-id }\n"
        )
    made = (made + fit).replace("ROOT", about["model"])
    return (
        HEADER
        + "apiVersion: foliolight/view-schema/v1\nkind: ViewSchema\nmetadata:\n"
        + f"  id: builtin:oscal/{name}{'-xml' if xml else ''}\n"
        + f"  name: OSCAL {about['name']}{' (XML)' if xml else ''}\n"
        + "  version: 1.0.0\n"
        + f"  description: {about['description']}\n"
        + "  license: Apache-2.0\nmatch:\n"
        + f"  formats: [{'xml' if xml else 'json, yaml'}]\n  all:\n"
        + f"    - oscal: {{ model: {about['model']}, versions: \">=1.0.0, <2.0.0\" }}\n"
        + made
    )


def manifest() -> str:
    text = HEADER + f"""apiVersion: foliolight/schema-pack/v1
kind: SchemaPack
metadata:
  id: foliolight/oscal
  name: Views for OSCAL
  version: 1.0.0
  description: >-
    Views for the seven OSCAL models, with unmodified copies of the JSON
    and XML schemas NIST publishes for OSCAL {VERSION}. Foliolight is not
    affiliated with or endorsed by NIST. A difference from a schema is not a statement
    about what any program requires.
  license: Apache-2.0
  publisher:
    name: Foliolight
requires:
  viewSchemaApi: foliolight/view-schema/v1
formats:
"""
    for name, schema in MODELS.items():
        title = re.search(r"^name: (.*)$", body(SOURCE / f"{name}.yaml"), re.MULTILINE)[1]
        text += f"  - id: oscal-{name}\n    name: OSCAL {title}\n"
        text += f"    file: structure/oscal_{schema}_schema.json\n"
        text += f"    xml: structure/oscal_{schema}_schema.xsd\n"
    text += "schemas:\n"
    for name in MODELS:
        text += f"  - path: views/{name}.view.yaml\n  - path: views/{name}-xml.view.yaml\n"
    return text


def provenance() -> str:
    lines = [HEADER + "files:"]
    for schema in MODELS.values():
        file = f"oscal_{schema}_schema.json"
        data = (PACK / "structure" / file).read_bytes()
        lines += [
            f'  - file: "structure/{file}"',
            f'    sourceUrl: "{RELEASE}/{file}"',
            f'    id: "{json.loads(data)["$id"]}"',
            f'    sha256: "{hashlib.sha256(data).hexdigest()}"',
        ]
    for schema in MODELS.values():
        file = f"oscal_{schema}_schema.xsd"
        data = (PACK / "structure" / file).read_bytes()
        lines += [
            f'  - file: "structure/{file}"',
            f'    sourceUrl: "{RELEASE}/{file}"',
            f'    sha256: "{hashlib.sha256(data).hexdigest()}"',
        ]
    return "\n".join(lines) + "\n"


def main() -> int:
    if "--fetch" in sys.argv:
        (PACK / "structure").mkdir(parents=True, exist_ok=True)
        for schema, ending in ((s, e) for s in MODELS.values() for e in ("json", "xsd")):
            file = f"oscal_{schema}_schema.{ending}"
            with urllib.request.urlopen(f"{RELEASE}/{file}", timeout=60) as response:
                (PACK / "structure" / file).write_bytes(response.read())
    made = {"pack.yaml": manifest()}
    for name in MODELS:
        made[f"views/{name}.view.yaml"] = view(name, False)
        made[f"views/{name}-xml.view.yaml"] = view(name, True)
    if "--check" in sys.argv:
        # The hashes on record come first, so a changed schema is caught.
        made["PROVENANCE.yaml"] = provenance()
        now = {n: (PACK / n).read_text(encoding="utf-8") for n in made if (PACK / n).is_file()}
        stale = [n for n, text in made.items() if now.get(n) != text]
        for name in stale:
            print(f"out of date: {name}", file=sys.stderr)
        wrong = [(n, p) for n in MODELS for p in unknown_paths(n, made[f"views/{n}.view.yaml"])]
        for name, path in wrong:
            print(f"{name}: nothing in the published schema is at {path}", file=sys.stderr)
        return bool(stale or wrong)
    if "--fetch" in sys.argv:
        made["PROVENANCE.yaml"] = provenance()
    for name, text in made.items():
        (PACK / name).parent.mkdir(parents=True, exist_ok=True)
        (PACK / name).write_text(text, encoding="utf-8")
    print(f"wrote {len(made)} files")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
