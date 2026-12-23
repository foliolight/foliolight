# Specification: Comments Store v1

Status: Draft v0.1. Spec ID: `foliolight/comments/v1`.

## 1. Purpose and decisions

Reviewers attach comments to a specific file and a specific location in it. Comments are stored locally only.

Owner decisions:

- Comments live in a **sidecar file in the same folder as the source files**, one per document-type folder.
- Comments must **survive across file versions** as long as the identifier of the control or area they refer to still exists.
- If the folder is **not writable**, commenting is **disabled** for that folder, with an explanation.
- Assume **one reviewer at a time** per library.

## 2. Why per folder, not per file

A per-file sidecar would be tied to one version (`ssp-2026-07.json`) and would have to be migrated every time a newer file arrives. A per-folder sidecar covers the whole version group, so a comment on control AC-2 in July's SSP automatically appears on AC-2 in October's SSP.

## 3. Location and name

- Path: `<CSP folder>/<document-type folder>/.foliolight-comments.yaml` (ASSUMPTION A-08). Files in folders below the document-type folder use the same comments file, so versions kept in a folder for each month share their comments.
- A document that is in no document-type folder, or was opened on its own, uses the folder it is in.
- A comments file that is a link, or not a normal file, is refused.
- Created only when the user adds the first comment in that folder.
- Excluded from library listings and from format detection.
- On Windows, the leading dot does not hide the file. That is intentional: users should be able to see that review notes are present.

## 4. Format

YAML safe subset (no anchors, aliases, or tags), UTF-8, written in a stable order (comments sorted by `id`, keys in a fixed order) so diffs stay readable.

```yaml
apiVersion: foliolight/comments/v1
kind: CommentStore
scope:
  csp: Aster Example Cloud          # informational; actual scope is the folder
  documentType: SSP
comments:
  - id: 01JBQ6Z7X4M9T2K8V3N5R0PWDA  # ULID: sortable and unique
    anchor:
      kind: oscal-control-id        # see Section 5
      value: ac-2
      source: /system-security-plan/control-implementation/implemented-requirement
      key: control-id
      inside: /statements/0         # only when the comment is on a part of the item
      fallback: /system-security-plan/control-implementation/implemented-requirements/14/statements/0
    fingerprint: sha256:4f1c...a9   # canonical hash of the anchored node when last confirmed
    excerpt: "Account management is implemented through the central identity service..."
    seenIn:
      - file: ssp-2026-07.json
        sha256: 7d0e...41
        state: attached
        at: 2026-08-03T14:22:05Z
      - file: ssp-2026-10.json
        sha256: c2b9...0f
        state: changed
        at: 2026-10-14T09:10:44Z
    author: J. Reviewer             # free text (ASSUMPTION A-09)
    created: 2026-08-03T14:22:05Z   # UTC ISO 8601 (ASSUMPTION A-12)
    updated: 2026-10-14T09:12:01Z
    status: open                    # open | resolved | accepted-risk | info
    severity: moderate              # optional: low | moderate | high
    tags: [account-review]
    text: |
      Clarify the frequency of privileged account reviews.
```

Field notes:

- `excerpt` stores up to 300 characters of the anchored content when the comment was created, so a reviewer can see what the comment referred to even if it later orphans. It can be disabled by setting (`comments.storeExcerpts: false`) for sensitive environments, at the cost of a weaker orphan experience.
- `text` is plain text with a small safe Markdown subset (ASSUMPTION A-16).
- `seenIn` keeps at most the last 20 files per comment. `file` is relative to the folder of the comments file. `sha256` is empty when a very large file had not been read to its end yet.
- Fields that Foliolight does not know are kept when it saves.
- If any part of the file is not understood, the whole file is read-only in Foliolight, because saving it again would lose that part. That includes a name used twice, a second YAML document, a YAML tag, and text that is not UTF-8.
- `text` can have 20,000 characters, and a file 20,000 comments.

## 5. Anchor kinds

Anchors are tried in order of stability. The UI picks the most stable kind available when a comment is created.

An anchor has these fields:

| Field | Meaning |
| --- | --- |
| `kind`, `value` | What the item is, from the table below |
| `source` | Where items of this kind are. For OSCAL these are the element names on the way, which are the same for JSON, YAML and XML. For `schema-key` it is the path of the records |
| `key` | The field that holds `value` |
| `inside` | The way from the item to the exact place, when the comment is on a part of it |
| `label` | What the item is called, when `value` is a UUID. Up to 100 characters, and only when excerpts are kept |
| `fallback` | The position when the comment was made |

The nearest item with an identity is used, from the place outwards. The document's own UUID does not count, because it is new in each version. A key that is used by several records does not count either.

| Kind | Value | Stable across versions? | Formats |
| --- | --- | --- | --- |
| `oscal-control-id` | Control ID such as `ac-2` or `ac-2.1` | Yes | OSCAL |
| `oscal-uuid` | Object UUID (for example, a POA&M item, finding, component) | Usually: OSCAL UUIDs are meant to be stable, but some tools regenerate them | OSCAL |
| `schema-key` | A `rowKey` value defined by the active view schema (for example, a POA&M item ID) | Yes, when the key is stable | Any with a view schema |
| `json-pointer` | RFC 6901 pointer | No: shifts when items are inserted | JSON, YAML |
| `xml-path` | A position such as `/catalog[0]/group[2]`, counted from 0 among all children | No | XML |
| `file` | The document type as a whole | Yes | Any |

There is no anchor for a range of lines. A comment started in the source view is attached to the item on that line, so that it can be found again.

## 6. Fingerprints

The fingerprint is a SHA-256 hash of a canonical form of the anchored node:

- **JSON and YAML**: converted to the JSON model and serialized with RFC 8785 JSON Canonicalization Scheme (sorted keys, normalized numbers and strings). Numbers with more than 15 digits keep their digits, so that a change in the last one counts.
- **XML**: a simplified canonical form: element and attribute names without prefixes, attributes sorted, namespace declarations dropped, whitespace-only text dropped, other text trimmed.

The same content in JSON and XML yields different fingerprints. When a CSP switches formats, comments still resolve by stable anchor and show **Changed** once; confirming them updates the fingerprint.

Fingerprints and file hashes are used for change detection, not as a security control.

## 7. Resolution and drift

When the user opens a file, each comment in that folder's sidecar is resolved against it.

In a folder whose files are not versions of one document (`Other`, or no document type), a comment is shown only for a file named in its `seenIn`, or where its item is surely present. The panel says how many comments are about other files.

```mermaid
flowchart TD
  Start["Comment in sidecar"] --> Primary{"Primary anchor resolves?"}
  Primary -->|Yes| FP{"Fingerprint matches?"}
  FP -->|Yes| Attached["Attached"]
  FP -->|"No, and the anchor is an identity"| Changed["Changed: content differs since comment"]
  FP -->|"No, and the anchor is a position"| Fallback
  Primary -->|No| Fallback{"Same content at the old position,<br/>or next to it for positional anchors?"}
  Fallback -->|Yes| Relocated["Attached (relocated)"]
  Fallback -->|No| Orphaned["Orphaned"]
```

| State | Meaning | UI |
| --- | --- | --- |
| Attached | Same anchor, same content | Shown in place |
| Attached (relocated) | Found by fallback pointer with identical content | Shown in place with a small "moved" note |
| Changed | Anchor found, content changed | Shown in place with a "content changed since this comment" badge and the stored excerpt for comparison. Actions: Confirm (updates fingerprint), Reopen, Resolve |
| Orphaned | Anchor not found in this file | Listed in an "Orphaned" group in the comments panel. Actions: Re-anchor (pick a node), Convert to file-level, Resolve, Delete. Never deleted automatically |

Every comment is resolved each time a file is opened, whether it is newer or older. `seenIn` records the result only when the user works on a comment, because opening a file never writes anything.

## 8. Writes

- **Writability check**: when the user first starts a comment in a folder, Foliolight attempts to create and delete a temporary file there. If that fails (read-only share, permissions, Controlled Folder Access, policy), commenting is disabled for that folder and the panel explains why and what to ask IT for.
- A comments file marked as read-only is left alone, even where the system would allow replacing it.
- **Atomic write**: write a temporary file next to it, flush, then replace the original. If the replacement fails, the original is untouched and the user is told.
- **External change check**: before every write, the sidecar is read again and only the one comment is changed in it, so what others added stays. If the file changes during that moment, it starts again. There is no lock, so of two saves in the same few milliseconds the later one wins. If the same comment was changed by someone else, nothing is saved: the user sees both versions and chooses which to keep.
- Writes happen only on explicit user actions (add, edit, change status, delete, confirm, re-anchor).

## 9. Sensitivity warnings

The first time a user adds a comment in a library, Foliolight shows a one-time notice (repeatable from Help). The setting `comments.noticed` remembers the libraries where it was shown.

- Comments are saved next to the package files in `.foliolight-comments.yaml`.
- Anyone who can read the folder can read the comments.
- If the folder is copied, zipped, or sent to someone (including back to a CSP), the comments go with it.
- If the folder is synced (for example, OneDrive), the comments are synced too.
- To share findings deliberately, use **Export**.

If the folder is inside a known sync root (the OneDrive folders Windows names, or folder names that OneDrive and SharePoint sync give), the notice says so explicitly. Other sync products are not recognized.

## 10. Export

| Format | Content |
| --- | --- |
| Markdown | Grouped by CSP, then document type, then status. Includes the state, the text, and, if wanted, the label and the excerpt. In the text, lists, bold and code stay; headings, links, pictures and HTML become plain text. |
| CSV | One row per comment. RFC 4180. Cells starting with `=`, `+`, `-`, `@`, tab, or carriage return are prefixed with a single quote to prevent spreadsheet formula injection. UTF-8 with byte order mark for Excel compatibility. |
| JSON | The comments v1 structure plus resolved state, current file, and resolved location. |

Export scope can be one folder, one CSP, or the whole library, and can be filtered by status. Exports are written only where the user chooses, with the same rules as [other exports](export.md).

The state in an export is the one in the newest version of what the comment was made on. Folders named after a date or a version, such as `2026-08`, hold versions of one document. Other folders, and files shown with different views, are documents of their own. An item that is gone from the newest version is reported as not found, even when an older version still has it. In a folder of unrelated files it is the file the comment was made on. The export says how many comments files could not be read.

**Interoperability** (future): mapping comments to OSCAL assessment-results observations or findings is an [open question](../community/open-questions.md#6-comment-portability).

## 11. Protection

- Sidecars inherit the folder's NTFS permissions. Foliolight does not change permissions.
- Encryption of the comments store is out of scope for v1. Agencies that need it should rely on folder permissions or encrypted volumes.
- Comment text is never logged.
