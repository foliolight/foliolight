# Shipping views with your package: a guide for AI agents

You are making a **view pack**: data files that tell Foliolight how to show a
provider's files as tables and fields. A provider puts the pack inside its
package. A reviewer who opens a file there is offered the views, and chooses
whether to use them. A pack holds no code.

Follow the steps in order. Every command has to succeed before the next step.

## Rules that are never broken

1. Work only from **made-up samples**. A sample has the field names and the
   shape of a real file, and invented values. Never put a real package file,
   or any value from one, into the pack, a sample, a commit or a message.
2. Use `example.com` for every address, and invented names for systems, people
   and products.
3. A pack contains only `.yaml`, `.yml`, `.json`, `.md`, `.txt` and `.png`
   files, plus `SHA256SUMS` and its signature. No scripts, no hidden files, no
   links. At most 200 files and 5 MB.
4. If you only have a real file, stop and ask for a made-up sample, or write
   one yourself from the field names alone.

## What you need

- `foliolight-cli`, from a Foliolight release or built from Foliolight's
  repository (`cargo build -p foliolight-cli`, then `target/debug/foliolight-cli`).
  The commands below assume it is on your path; otherwise write its full path.
- The folder `packs/template` from Foliolight's repository.
- One made-up sample for each kind of file you want a view for.

The examples use `sample.json`. XML, YAML and CSV samples work the same way.

The commands below use an empty folder for settings, `--config try`, so that
nothing on the computer changes. Make it first: `mkdir try`.

## Steps

### 1. Copy the template

Copy `packs/template/pack` to a folder named exactly `foliolight-views`. The
template has one view, for `packs/template/samples/report.json`.

### 2. Name the pack

Edit `foliolight-views/pack.yaml`:

- `metadata.id`: `publisher/name`, small letters, digits and dashes. The
  publisher part is yours. `builtin`, `foliolight` and `local` are reserved.
- `metadata.name`, `description`, `publisher.name`, `license` (an SPDX
  identifier, such as `Apache-2.0`).

Every view's `metadata.id` starts with the same publisher.

Also replace what else the template says about its made-up example:
`publisher.url`, `docs/README.md`, and the copyright lines at the top of the
files, which are for your own notice.

### 3. Draft a view from the sample

```
foliolight-cli --config try schema infer sample.json --id publisher/view-name --out foliolight-views/schemas/view-name.view.yaml
```

Delete the template's view file, and list your view files under `schemas:` in
`pack.yaml`. (Until step 6 is run again, `pack validate` will say the pack was
changed.)

The draft is a start, not a finished view:

- Give it a real `name`, `description` and `license`. The name is taken from the
  sample's file name.
- The draft may describe its records under `datasets`, with `field:` columns,
  where the template puts a `source` and `path` columns in each section. Both
  forms work.
- The draft has a `fit` block, which lists what a file must or should have. If
  you rename or remove anything, delete the whole block: Foliolight then works
  it out from the view.

### 4. Make the view good

Edit the view. This is what you need most often.

**Which files it is for** (`match`). Name something only your files have, so
the view is not offered for others:

```yaml
match:
  formats: [json]            # json, yaml, xml or csv
  all:
    - rootKey: scanReport    # JSON and YAML: the top field
    # - rootElement: report  # XML: the main element
    # - jsonSchemaId: https://example.com/schemas/report-*.json   # "$schema"
    # - csvHeaders: { includes: [id, severity] }                  # CSV
    # - exists: /report/findings
```

**Paths.** `/a/b` starts at the top, `a/b` at the current item, `*` is any one
child, `**` any depth, `@name` an XML attribute, `props[name=x]/value` picks by
a value. In YAML, put a path that starts with `@` in quotes: `"@id"`. For a list
in XML, name the repeated element, such as `/report/findings/finding`.

**Sections.** Each has an `id`, a `label`, a `source` path and a `layout`:

| `layout` | Shows | Needs |
| --- | --- | --- |
| `fields` | Labels and values | `fields: [{ path, label, format }]` |
| `table` | One row per item of the source, such as `/report/findings/*` | `columns`, and if you like `rowKey` (the path that names a row), `filters`, `detail` |
| `text` | One long text | `source` pointing at it |
| `list` | A list of values | `source: /report/notes/*` |
| `cards` | Small groups, one per item | `fields` |

A filter names a column by its **label**: `- { column: Severity, type: enum }`.
The template shows `filters` and `detail`.

**Formats** of a value: `text`, `markdown`, `date`, `number`, `boolean`,
`badge` (with `badges: { value: success | warning | danger | info | neutral }`),
`enum-label` (with `enumLabels`), `list`, `count`, `code`, `control-id`.

A table with `detail` shows the whole record when a row is chosen. Group views
into tabs with `pages`, and count records in charts with `datasets` and a
`dashboard` layout: see [the view format](../specs/view-schema.md).

Views show what a file says. They never state that something is compliant,
approved or ready to submit, and their labels must not either.

### 5. Check the view

```
foliolight-cli schema validate foliolight-views/schemas/view-name.view.yaml --strict
```

### 6. Write the list of hashes

Run this after **every** change to the pack:

```
foliolight-cli pack hash foliolight-views
```

### 7. Check the pack

```
foliolight-cli pack validate foliolight-views
```

This is the test of success: it ends with exit code 0 and says `no mistakes
found`. "Not signed" is expected unless you sign it (step 9).

### 8. Check that the views work on your samples

```
foliolight-cli --config try pack install foliolight-views --allow-unsigned
foliolight-cli --config try detect --fit sample.json
```

`Views:` must name your view, and `Fit:` must say `the view fits`. If it says
`with differences`, every line under it must be something you meant to leave
out. Read the lines: the exit code is 0 even when no view matches.

**This is not enough.** `detect --fit` can say a view fits when it shows
nothing: it does not check the paths of `fields` and `text` sections, and for
XML it does not notice a mistyped table source or a field you left out. So
export every table, and check the number of rows and the values:

```
foliolight-cli --config try export sample.json --view publisher/view-name --dataset table:findings --format csv --out rows.csv
```

`table:findings` is the table section with `id: findings`; for a view with
`datasets`, give the dataset's id. Compare the columns with the sample, so that
nothing you wanted is missing. Run both checks for each sample.

If you can run the app, also copy `foliolight-views` beside a sample, open the
sample, choose **Use this view** and look at every section. This is what a
reviewer sees.

To install a changed pack again, first run
`foliolight-cli --config try pack remove publisher/name`.

### 9. Sign it (recommended)

Sign `foliolight-views/SHA256SUMS` with [minisign](https://jedisct1.github.io/minisign/):
`minisign -Sm foliolight-views/SHA256SUMS`. It writes `SHA256SUMS.minisig`
beside it. Keep the secret key off the machine that builds packages, and
publish the public key on your own site. A reviewer who trusts your key sees
that the views are yours. Without it, Foliolight says that nothing vouches for
them.

### 10. Ship it

Put the `foliolight-views` folder at the top of your package, beside the
documents, or in the folder of the documents it is for. It also works inside a
zip archive of the package. Do not rename it.

Foliolight looks in the folder of the opened file and then upwards, as far as
the folder of the system, and uses the first `foliolight-views` it finds. It
offers the views that match the file. It does not offer a pack that was changed
after it was hashed, that has mistakes, or that a reviewer's organization does
not allow, and it says why.

## Offering a pack to the project

A pack can also be offered for later releases of Foliolight by pull request:
see [packs/providers](../../packs/providers/README.md). Being listed means the
pack follows the format. It does not mean the project endorses it, the
publisher or anything its views show.
