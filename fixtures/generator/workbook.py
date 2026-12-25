# SPDX-FileCopyrightText: The Foliolight Contributors
# SPDX-License-Identifier: Apache-2.0
"""An Excel workbook the way providers fill them in: a title and some facts
above the table, dates, a formula, a hidden sheet, and a sheet of notes.

Every name and value here is made up.
"""

from __future__ import annotations

from pathlib import Path
from xml.sax.saxutils import escape

from fixtures.generator.common import COMPONENTS, make_deterministic_zip, make_rng

XML = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n'
MAIN = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
REL = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
PACKAGE = "http://schemas.openxmlformats.org/package/2006"
HEADINGS = (
    "POAM ID", "Weakness Name", "Asset", "Original Detection Date", "Scheduled Completion Date",
    "Risk Rating", "Status", "Days Open", "Comments",
)
RATINGS = ("High", "Moderate", "Moderate", "Low")
WEAKNESSES = ("Outdated library", "Missing log review", "Weak cipher offered", "Unused account")
PEOPLE_NOTE = "Prepared for an example. Not a real plan."


class _Book:
    """Collects texts, which cells refer to by number."""

    def __init__(self) -> None:
        self.texts: list[str] = []

    def cell(self, at: str, value: str | int | tuple[str, int]) -> str:
        if isinstance(value, tuple):
            kind, number = value
            if kind == "date":
                return f'<c r="{at}" s="1"><v>{number}</v></c>'
            return f'<c r="{at}"><f>E{at[1:]}-D{at[1:]}</f><v>{number}</v></c>'
        if isinstance(value, int):
            return f'<c r="{at}"><v>{value}</v></c>'
        if value not in self.texts:
            self.texts.append(value)
        return f'<c r="{at}" t="s"><v>{self.texts.index(value)}</v></c>'

    def sheet(self, rows: list[tuple[int, list[str | int | tuple[str, int]]]]) -> str:
        out = []
        for number, cells in rows:
            made = [self.cell(f"{chr(65 + i)}{number}", c) for i, c in enumerate(cells) if c != ""]
            out.append(f'<row r="{number}">{"".join(made)}</row>')
        return f'{XML}<worksheet xmlns="{MAIN}"><sheetData>{"".join(out)}</sheetData></worksheet>'


def _items(count: int, salt: str, status: tuple[str, ...]) -> list[list[str | int | tuple[str, int]]]:
    rng = make_rng(salt)
    rows: list[list[str | int | tuple[str, int]]] = []
    for i in range(count):
        found = 46023 + rng.randrange(200)
        due = found + 30 * rng.randint(1, 6)
        note = "" if i % 3 else "Waiting for a change window.\nSee the example ticket."
        rows.append([
            f"EX-{salt[0].upper()}{i + 1:03}", WEAKNESSES[rng.randrange(4)], COMPONENTS[rng.randrange(10)],
            ("date", found), ("date", due), RATINGS[rng.randrange(4)], status[i % len(status)],
            ("formula", due - found), note,
        ])
    return rows


def generate_workbook(out: Path) -> None:
    book = _Book()
    top = [
        (1, ["Example plan of action and milestones"]),
        (2, ["Provider", "Aster Example Cloud", "System", "Example Core Platform"]),
        (4, list(HEADINGS)),
    ]
    opened = _items(24, "open", ("Open", "Open", "Risk adjusted"))
    closed = _items(9, "closed", ("Completed",))
    sheets = [
        ("Open POA&M Items", "", book.sheet([*top, *((i + 5, row) for i, row in enumerate(opened))])),
        ("Closed POA&M Items", "", book.sheet([(1, list(HEADINGS)), *((i + 2, r) for i, r in enumerate(closed))])),
        ("Instructions", "", book.sheet([(1, [PEOPLE_NOTE]), (3, ["Give every item its own ID."])])),
        ("Lists", ' state="hidden"', book.sheet([(i + 1, [r]) for i, r in enumerate(("High", "Moderate", "Low"))])),
    ]
    names = "".join(
        f'<sheet name="{escape(name)}" sheetId="{i}"{state} r:id="rId{i}"/>'
        for i, (name, state, _) in enumerate(sheets, 1)
    )
    parts = "".join(
        f'<Relationship Id="rId{i}" Type="{REL}/worksheet" Target="worksheets/sheet{i}.xml"/>'
        for i in range(1, len(sheets) + 1)
    )
    parts += f'<Relationship Id="rId90" Type="{REL}/styles" Target="styles.xml"/>'
    parts += f'<Relationship Id="rId91" Type="{REL}/sharedStrings" Target="sharedStrings.xml"/>'
    kinds = "application/vnd.openxmlformats-officedocument.spreadsheetml"
    overrides = "".join(
        f'<Override PartName="/xl/{part}" ContentType="{kinds}.{kind}+xml"/>'
        for part, kind in [
            ("workbook.xml", "sheet.main"), ("styles.xml", "styles"), ("sharedStrings.xml", "sharedStrings"),
            *((f"worksheets/sheet{i}.xml", "worksheet") for i in range(1, len(sheets) + 1)),
        ]
    )
    texts = "".join(f'<si><t xml:space="preserve">{escape(t)}</t></si>' for t in book.texts)
    files = {
        "[Content_Types].xml": f'{XML}<Types xmlns="{PACKAGE}/content-types">'
        '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
        f'<Default Extension="xml" ContentType="application/xml"/>{overrides}</Types>',
        "_rels/.rels": f'{XML}<Relationships xmlns="{PACKAGE}/relationships">'
        f'<Relationship Id="rId1" Type="{REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>',
        "xl/workbook.xml": f'{XML}<workbook xmlns="{MAIN}" xmlns:r="{REL}"><sheets>{names}</sheets></workbook>',
        "xl/_rels/workbook.xml.rels": f'{XML}<Relationships xmlns="{PACKAGE}/relationships">{parts}</Relationships>',
        "xl/styles.xml": f'{XML}<styleSheet xmlns="{MAIN}">'
        '<fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts>'
        '<fills count="1"><fill><patternFill patternType="none"/></fill></fills>'
        "<borders count=\"1\"><border/></borders>"
        '<cellStyleXfs count="1"><xf numFmtId="0"/></cellStyleXfs>'
        '<cellXfs count="2"><xf numFmtId="0" xfId="0"/><xf numFmtId="14" xfId="0" applyNumberFormat="1"/></cellXfs>'
        "</styleSheet>",
        "xl/sharedStrings.xml": f'{XML}<sst xmlns="{MAIN}" uniqueCount="{len(book.texts)}">{texts}</sst>',
        **{f"xl/worksheets/sheet{i}.xml": sheet for i, (_, _, sheet) in enumerate(sheets, 1)},
    }
    path = out / "workbook" / "plan.xlsx"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(make_deterministic_zip([(n, t.encode()) for n, t in files.items()]))
