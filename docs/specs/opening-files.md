# Specification: Opening Files, Choosing Views, and Checks on Open

Status: Draft v0.1. Responds to [issue #6](https://github.com/foliolight/foliolight/issues/6) and owner direction of 2026-11-20.

Built so far: matching and suggestions, views saved for a folder, the fit check and its notices, and the structure check. **Review files** (3A) and the ways into the view builder are built too.

## 1. Goals

- A reviewer who does not know what a schema or a machine-readable format is can still open any file and get to a useful screen.
- Every file opens. A problem with the view never stops the reviewer from seeing the raw content.
- Checks are fast and never block reading.
- Problems are explained in plain language, with one obvious next step.

### Vocabulary in the UI

The interface never says "schema." It says **view** (how a kind of file is displayed) and **fields** (the named pieces of data in a file). The specs keep the technical terms.

## 2. The flow

```mermaid
flowchart TD
  Open["Reviewer opens a file"] --> Read{"Can the file be read?"}
  Read -->|No| CantRead["Cannot read panel with a plain explanation, readable text, and copyable details"]
  Read -->|Yes| Bound{"Has this folder already been given a view?"}
  Bound -->|Yes| Fit["Quick fit check against the folder's view"]
  Fit -->|Fits| ShowView["Open in the folder's view"]
  Fit -->|"Fits, with differences"| Diff["Open in the view, with a notice about new or missing fields"]
  Fit -->|"Does not fit"| NoFit["Does-not-fit panel offering other views, the builder, or the raw structure"]
  Bound -->|No| Suggest{"Does an installed view match?"}
  Suggest -->|"One or more"| Offer["Suggest the best match"]
  Offer -->|"Reviewer accepts"| ShowView
  Offer -->|"Reviewer declines or skips"| Builder["Outline, with a quiet offer to build a view"]
  Suggest -->|None| Builder
  ShowView --> Structure["Structure check runs in the background"]
  Diff --> Structure
```

At every point, **Outline** and **Source** remain one click away, so the reviewer can always see what is in the file.

## 3. Choosing a view the first time

When a file is opened in a document-type folder that has no view yet:

1. **Match.** Compare the file against every installed view (built-in, packs, the user's own) using each view's `match` rules: format, OSCAL model and version, `$schema` value, root key, and the paths the view requires. Matching reads the top-level fields in one capped pass over the file, because a deciding field can come late in it.
2. **Suggest.** If one or more views match, show the best one first:

   ```
   This looks like a vulnerability report.
   Foliolight has a view for it: "Vulnerability report dashboard" (Example Publisher, verified).
   [Use this view for this folder]  [Use it just for this file]  [See other views]  [Build my own view]
   ```

   "Use this view for this folder" saves a binding for the folder (Section 6) so every file in it opens the same way.
3. **Build.** If nothing matches, the file opens in Outline with a quiet notice that offers **Build a view**. The builder never opens by itself, because most people who open a file want to read it. "Build a view", or "Build my own view" in a suggestion, opens the [view builder](ui.md#5-schema-builder) with a draft inferred from the file, already showing a preview. The reviewer can save it for this folder.

When the package ships views of its own ([packs that come with a package](schema-pack.md#5a-packs-that-come-with-a-package)), a notice also offers those made for the file, above the other suggestion: **Suggested by the provider**, with what the pack calls itself and its publisher, whether anything vouches for that, and **Use this view**. Nothing changes until it is chosen. A pack that cannot be offered is named with the reason.

## 3A. Reviewing a new system's files

When a system folder is seen for the first time, Foliolight checks its files against the formats it knows and offers one screen, **Review files**. The first library added does this for each system in it.

- Files are grouped into rows: those in the same folder with the same result make one row. A view whose own rules fit, with no published format to compare against (an XML document, or a reviewer's own view), is listed as **Looks like**, so it is never accepted by the Confirm button.
- Each row shows the format it matched and a status, with an icon and words:
  - **Matches** (green): exactly one known format, every required top-level field present with the right type, and no differences in the sampled structure check.
  - **Looks like** (amber), with the differences listed: the best match has something missing or different, or two formats tie.
  - **Not recognized** (grey): offers the outline or the view builder.
- One **Confirm** button accepts every green row. Amber and grey rows are decided one at a time, or skipped. Skipping is always allowed, and nothing here stops anyone reading files.
- Confirming saves the choice of view for that folder in the app config (Section 6). Nothing is written in the library. The choice covers the whole folder only when nothing else there would be shown differently. Otherwise, and always for files directly in the system folder, it covers a file name pattern (digits become `*`, so next month's file is covered), or the exact names when a pattern would reach a file of another row.
- A folder is reviewed once every row in it has been decided or skipped. The app records that in `reviewed` in the config. At most 2,000 files are checked at a time; any others are checked when opened.
- The check runs in the background, shows progress, can be cancelled, and skips cloud-only files.
- A system folder that appears later, seen on refresh, gets a quiet notice, "New system found. Review its files", which opens the same screen. A new document-type folder in a known system is treated the same way.
- Files added later to a folder already set up are checked when they are opened (Section 5).

"Matches" is a statement about structure. It never means compliant, valid for submission, or accepted.

## 4. Informational structure check

When the file declares or is known to follow a published schema, and that schema is available locally, Foliolight checks the file against it in the background.

- **Which files:** JSON and YAML against a JSON Schema, and OSCAL XML against NIST's XML Schema (XSD). A JSON Schema cannot describe XML or CSV, so those are never compared with one and are not called "Looks like" one. An XML file is matched to its XSD by the name and namespace of its first element.
- **XML Schema support:** Foliolight reads the XSDs with its own reader, which covers what the OSCAL schemas are written in: elements, sequences, choices, groups, attributes, extensions, patterns and lists of values. Anything else is left unchecked, and the result says the check was partial. The file is read once from start to end.
- **Where the schema comes from:** bundled with the app (OSCAL JSON schemas, and the JSON schemas FedRAMP publishes, see [bundled-program-schemas](bundled-program-schemas.md)) or shipped in a pack (`structureSchema`, see [view-schema](view-schema.md#15-structure-schema-informational-check)). Schemas are never downloaded. A schema reference (`$ref`) that points outside the local schema files is not followed, and the result says the check was partial.
- **When:** after the file has been read, on a background thread. It never delays opening. It can be switched off in Settings, and is then run from its button.
- **Result:** a button beside the view chooser that gives the number of differences, and a panel:

  ```
  Structure check (informational): 3 issues
  Compared with: OSCAL 1.1.2 system security plan (bundled)
    - Line 1,204: "implementation-status" must be one of: implemented, partial, planned, alternative, not-applicable. Found: "in progress".
    - Line 2,881: required field "party-uuid" is missing.
    - ...
  This is not a compliance or conformance determination.
  ```

- **Limits:** stops after 200 issues and a 10-second budget for very large files, and says so. Results are kept for the session only.
- **Wording for program schemas:** the result names the schema and its date, says a file that differs may still be acceptable, and never says "valid for submission" or "compliant." The check can be switched off per bundled pack.
- **Phasing:** OSCAL JSON and the bundled FedRAMP schema files in Phase 2. Pack-supplied JSON Schemas and the bundled pack's views in Phase 4. OSCAL XML (XSD) in Phase 7.

## 5. Opening a file in a folder that already has a view

The **quick fit check** compares the file with the folder's view using its [fit rules](view-schema.md#14-fit-rules).

- **What it reads:** the top of the structural index and a sample of records (500 by default, ASSUMPTION A-29) from each dataset. It does not wait for the whole file to be indexed. For large files it re-checks quietly when indexing completes and updates the notice only if the result changes.
- **Target speed:** under 200 ms for typical files, measured as part of the [performance budgets](../testing/test-strategy.md#6-performance-budgets).

### Outcomes

| Outcome | What it means | What the reviewer sees |
| --- | --- | --- |
| **Fits** | Required and expected fields are present; no significant new fields. | Nothing extra. The status bar shows which view is in use. |
| **Fits, with differences** | Required fields are present, but some expected fields are missing, or the file has new fields the view does not show. | The view opens normally with a notice (5.1). |
| **Does not fit** | One or more required fields are missing, or the file is a different kind of document. | The file opens in Outline, with a panel explaining why (5.2). |
| **Cannot read** | The file is damaged, incomplete, too large, or uses something Foliolight refuses for safety (for example, an XML DTD). | A panel explaining why (5.3). The builder is not offered because there is nothing reliable to build from. |

### 5.1 Fits, with differences

```
This file has 4 fields this folder's view doesn't show yet,
for example "remediation owner" and "vendor dependency".
2 fields the view expects are missing, so the "Due date" and "Owner" columns are blank for this file.

[Add the new fields to this folder's view]  [Not now]  [Don't show this again for these fields]
```

- **Add the new fields** opens the builder at the right step, with the new fields pre-selected and a live preview. Saving updates the folder's view.
  - If the folder's view came from the app or a pack, Foliolight saves a **personal copy** that extends it (`extends`), so the original stays unchanged and pack updates still apply underneath.
  - The builder also offers **Save as a new view** for when this file really is a different variant, which can then be bound to files that match a name pattern (Section 6).
- **Don't show this again** adds those fields to the view's hidden list for this folder.
- Missing expected fields are only a notice. Charts that need them show "No data for this chart in this file."

### 5.2 Does not fit

```
This file doesn't look like the others in this folder.
This folder uses the "Vulnerability report dashboard" view, which needs a list of findings.
This file looks like a system security plan instead.

[Open it with the System security plan view]  [Build a view for this file]  [Show the raw structure]
Is this file in the wrong folder?  [Show in File Explorer]  [Treat files like this as a different document type]
```

- The most likely matching views are offered first.
- **Build a view for this file** opens the builder with a draft from this file.
- **Foliolight does not move the file.** Moving or renaming package files is outside the read-only principle. Instead:
  - **Show in File Explorer** lets the reviewer move it themselves.
  - **Treat files like this as a different document type** adds a mapping rule in the app config (for example, files named `*ssp*` in this folder belong to SSP), with no change on disk.

### 5.3 Cannot read

```
Foliolight couldn't read this file.
It looks damaged or incomplete: the data ends unexpectedly about 92% of the way through.

[Copy technical details]
Technical details (for your IT team or the provider): JSON parse error at line 48,201, column 17: unexpected end of input.
```

What could be read before the damage is shown in the Outline and Source tabs under this panel.

Each refusal reason has its own plain-language sentence, for example:

- "This file is larger than the 512 MB limit set for this computer."
- "This file uses an XML feature Foliolight blocks for safety (a DTD). Ask the provider for a version without it."
- "This file is stored in the cloud and couldn't be downloaded by your sync app."

## 6. Folder views (bindings)

- A binding links a view to a document-type folder for one CSP, or to a file name pattern inside it. Bindings are stored in the app config (`schemaBindings`), not in the library, so nothing is written next to package files.
- The view chooser shows which view is in use, and offers to stop using it when it was chosen for this folder.
- Changing the folder's view later, or clearing it, is available from the view chooser and from the folder's context menu.

## 7. Accessibility

- Notices and panels are regions with headings. A notice is announced politely once when it appears, and buttons are reachable in normal tab order. The UI never steals focus without a user action.
- No outcome depends on color. Each has an icon, a heading, and plain text.
