# Specification: User Interface and Accessibility

Status: Draft v0.1. Wireframes are text sketches that show layout and content, not visual design.

These wireframes are validated with a clickable prototype and reviewer sessions before UI build-out; see [ui-prototyping](../design/ui-prototyping.md).

## 1. Design goals

- A non-technical reviewer gets value within a minute of pointing Foliolight at a folder.
- Consistent layout for every CSP and every format, so switching between 30 packages feels the same.
- Every function works by keyboard and with a screen reader.
- Calm, unobtrusive status: no blocking dialogs for background states (updates, indexing).

## 2. Main window

```
+--------------------------------------------------------------------------------------+
| [=] Foliolight  [Agency packages  v] [+]  [<] [>]                            [?] [*]   |
+----------------------+---------------------------------------------+-----------------+
| Library         [R]  | Agency packages / Aster Example Cloud / SSP | Details     [x] |
| [Filter         ]    | ssp-2026-10.json  [# SHA-256 ending 41ab 9c03] [|] |          |
| v Aster Example Cl.  | [Outline] [Source]        [Find in this file ] [^] [v] |      |
|   v SSP              |---------------------------------------------| (panel content) |
|     ssp-2026-10 Current                                            |                 |
|     ssp-2026-07      |              (viewer content)               |                 |
|   > SAP              |                                             |                 |
|   > SAR              |                                             |                 |
| > Brightwater Exam.  |                                             |                 |
+----------------------+---------------------------------------------+-----------------+
| JSON | 12.4 MB | Read to the end                                                     |
+--------------------------------------------------------------------------------------+
 [=] show or hide the library  [+] add a library  [<] [>] back and forward
 [R] refresh  [?] help  [*] settings  [|] show or hide details
```

One file is open at a time. Back and Forward return to files opened earlier, so there are no tabs for files. Find sits beside the view tabs because it searches the open file. The Document tab appears first when the file has a view, and the update indicator appears in the toolbar when update checks exist.

Regions (each is an ARIA landmark):

| Region | Landmark | Content |
| --- | --- | --- |
| Toolbar | `banner` | Library switcher, back and forward, update status, help, settings |
| Library | `navigation` named "Library" | CSP and document tree |
| Viewer | `main` | Breadcrumb, file header, view tabs, find, content |
| Side panel | `complementary` named "Details and comments" | Details or Comments tab |
| Status bar | `contentinfo` | Format, model, schema, indexing state, comment summary |

Panels are resizable with the mouse and with keyboard (focus the splitter, then arrow keys). Both side regions can be collapsed.

## 3. Library browser

```
LIBRARY                                      [R]
[Filter CSPs and files...                     ]

v Aster Example Cloud                    3 types
  v SSP                                  2 files
    * ssp-2026-10.json    JSON  12.4 MB  2026-10-14   [current]
      ssp-2026-07.json    JSON  11.9 MB  2026-07-02
    boundary.png          PNG    240 KB  2026-10-14   [attachment]
  > SAR                                  3 files
  > POAM                                 6 files
v Brightwater Example Hosting           mapped by rules
  > SSP  (from "01 - System Security Plan")
  > Misc 2                        Type not known
v Cobalt Example Systems
  v POAM
    ! poam-full.xml       XML    610 MB  2026-09-30   [over size limit]
    @ poam-link           link           skipped: points outside library
    ~ poam-2026-08.yaml   YAML    2 MB   cloud-only
```

- Rows show only listing metadata. Listing never reads file contents. New systems are the exception: their files are checked in the background and shown in the [Review files screen](opening-files.md#3a-reviewing-a-new-systems-files).
- Version ordering marked "estimated" when the strategy fell back (see [library-convention](library-convention.md#5-version-and-current-file-rules)).
- Context menu (also Shift+F10): Open, Pin as the current version, Show in File Explorer, Copy path, Set what this folder holds. A view for a folder is chosen from the view list of an open file.
- A `.zip` file opens like a folder. See [archives](library-convention.md#4a-archives).
- A supporting file opens beside the library: a picture is shown, a Markdown file is drawn as headings, lists and tables (no HTML, no pictures, no live links; the first 512 KB), and anything else is offered to another application.
- When the files in a folder are ordered by the date inside each file and that disagrees with the dates on disk, the folder shows a small note explaining which order is used.
- Status markers (`*`, `!`, `@`, `~`) always come with text, so meaning never depends on a symbol or color alone.

### Review files

Shown in the main area for new systems ([opening-files Section 3A](opening-files.md#3a-reviewing-a-new-systems-files)). It opens by itself when a library is added. Later it opens from a quiet notice above the library tree ("New system found. Review its files"), which appears after a refresh or when a library is switched to.

- A heading, the number of files in each status, a progress bar with **Cancel** while checking runs, **Confirm** for every matching file, **Skip the rest**, and **Open library now**.
- One row per group of files: status icon and words, the folder and file names, then the view and what differs. Each row can be decided on its own: **Use this view**, **Change view** or **Choose a view**, **Open a file**, or **Skip**. When nothing is left to decide, **Done** closes the screen.
- Rows that match come first, then those that look like a format, then the unrecognized ones.
- In narrow panes each row stacks into one column. Nothing scrolls sideways.

## 4. File viewer

### Document view (schema-driven)

```
Aster Example Cloud / SSP / ssp-2026-10.json            [# SHA-256 ending 41ab 9c03]
[Document] [Outline] [Source]                           [Find in this file        ]
View [OSCAL System Security Plan v] [... Options]  [Structure: no differences] [Compare...]
-------------------------------------------------------------------------------
System overview
    System name     Aster Example Cloud Platform
    Sensitivity     Moderate
    Description     The platform provides ...

Control implementations
  [Search these records ] [Filters]                        325 records  [Export...]
  +----------+-------------+------------+
  | Control  | Status      | Statements |
  +----------+-------------+------------+
  | Access control                  40 records
  | AC-1     | Implemented | 2          |
  | AC-2     | Partial     | 5          |
  +----------+-------------+------------+
  Showing 1 to 100 of 325                          [Load more]  [Show all 325]

> Back matter
```

- **View** lists **None**, the views made for this kind of file, and then the others. Under **Options**, **Use for this folder** saves the choice, **Stop using for this folder** removes it, and **Change this view** opens the builder. A file opened on its own has no folder to save a view for.
- [Views that come with the package](schema-pack.md#5a-packs-that-come-with-a-package) are listed first, under **Suggested by the provider**, and offered in a notice. While one that is not signed is shown, **From the package, not signed** stands beside **View**. It cannot be saved for the folder or changed, so **Build a view** stands in place of **Options**.
- A CSV file without a view opens as a **Plain table** of all its columns, with the headings, order and text of the file, and **View** lists it under None. It is not saved for a folder. The first 500 rows decide what kind of value a column holds. A later value of another kind is shown as it is and marked "Not in the expected form".
- A view can split a file into pages, shown as tabs inside the Document view, and can mark a section as closed to start with.
- A table has a search box, a **Filters** button that opens one list of values per filter, a count, and **Export...**. Column headings sort: first to last, last to first, then as in the file. A table can group its rows under headings with a count.
- Selecting a row shows the whole record in the Details panel, with **Open larger**, **Show in outline** and **Show in source**. The arrow keys move from row to row.
- **Open larger** shows the record in a window inside the app that fills most of it. Fields stand side by side, and long ones take the full width. The comments are below it, with the same choice of this record, the whole document or all as in the side panel, and can be written, changed and settled there. The record and the comments scroll separately, so the record can be read while writing. What was being written in the side panel goes along, and back again when the window closes. Esc closes it, and focus returns to **Open larger**.
- Long tables are read 100 rows at a time, with **Load more**. **Show all** is offered below 5,000 rows. While records are being read, the table says how many it has read.
- **Find in this file** searches the file, and each match is shown in the tab that is open. In Document, the view turns to the page, section, row or value that holds the match, marks it and brings it into sight. The keyboard stays in the search box.
  - A row further down a long table is shown with its own 100 rows, and **Show earlier**, **Go to the first** and **Load more** lead to the others.
  - A match that is only in the details of a record opens them in the Details panel. Where that panel would cover the view, **Show details** is offered instead.
  - A record that the filters or the search of its table leave out is not shown at once. A notice says so, with **Show this record**, which lifts them, and **Show in outline**.
  - A match in a part of the file the view leaves out is named as such, with **Show in outline**. The row or section it belongs to is marked, if there is one.
  - When several places show the match, the open page comes first, and then the order of the pages. Charts and counts are not places.
- A value that a view marks as an identifier or a file link can be followed. An embedded picture is shown within limits, and other embedded files are named with their type and size.

### Dashboard page (schema-driven)

A vulnerability report with the bundled FedRAMP views:

```
Cobalt Example Systems > VulnReports > vuln-2026-10.json
[Document] [Outline] [Source]          View [FedRAMP Vulnerability Detail Report v]
[Overview] [Open] [Accepted] [All]
-------------------------------------------------------------------------------------
                                                             [Show all as tables]
+-------------------+ +-------------------+ +-------------------+
| Total findings    | | Open              | | (!) Overdue       |
|   1,284           | |  412  32% of 1,284| |   37              |
+-------------------+ +-------------------+ +-------------------+
Findings by disposition      [table][export]  Open findings by exposure  [table][export]
Open            ######################  412   IRV+LEV       ######        58
Accepted        ##############          268   NIRV+LEV      ##########   121
False positive  ######                  104   NLEV          ############ 226
Fixed           ####################### 500   Not stated    #              7
```

- Every tile, bar, slice, and number in a chart table can be selected. It opens the page that lists those records, filtered to match. Each filter shows as a chip with its own remove button, and **Show all records** clears them. On a tab that lists only some records, the button is **Clear filters** and returns to those.
- **Show all as tables** turns every chart into a table, and the choice is remembered. Each chart also has its own button to switch, and an **Export** button that writes the numbers shown (see [export](export.md)). Ctrl+Shift+E exports the table or chart that has the focus.
- A chart whose field the file does not have says "Not stated in any of N records".
- Charts are edited in the [view builder](#5-schema-builder).
- **Chart** above a table counts its records by one column, chosen under **Chart this column**, without changing the view. It follows the filters and the search of the table. Dates are counted by month, or by quarter or year when there are many. With more than 20 values, the most common are shown and the rest are put together as "N other values". Records without a value keep their own bar. Selecting a bar narrows the table to its records, and the other bars stay.

Chart accessibility:

- Nothing is shown only as a picture. Bars and columns are lists of buttons with their label and value as text. A donut's drawing is hidden from screen readers, and its legend is the list of buttons. Each slice carries the same pattern as its legend entry, and what is missing is drawn as an outline.
- Every number is text, and parts of a stacked bar have an accessible name with their group, value, and record count.
- "Show as table" is always available.
- Colors are never the only signal: bars and legends carry their names, and the palette works with color-vision deficiencies and Windows high contrast themes.

### Outline view (any structured file)

```
[Expand all] [Collapse all]   Find: [implementation-status   ] 14 matches  [<] [>]
v system-security-plan  {object, 6 keys}
  > uuid  "8a3f..."
  v metadata  {object, 7 keys}
      title  "Aster Example Cloud SSP"
      last-modified  2026-10-14T10:00:00Z
  > system-characteristics  {object}
  v control-implementation  {object}
    v implemented-requirements  [array, 325 items]
      > [0]  control-id: ac-1
      > [1]  control-id: ac-2      (2 comments)
  ...
Path: /system-security-plan/control-implementation/implemented-requirements/1  [Copy]
```

### Source view

Read-only text with line numbers and syntax highlighting, paged by visible window. Go to line (Ctrl+G). A comment is about the item selected in the outline or in a table, not about a range of lines, so that it can be found in the next version.

### Large-file states

```
Opening poam-big.json (310 MB)
[==========>                   ] 34% indexed   [Cancel]
You can browse the top-level sections while indexing continues.
```

Progress is announced through a polite live region at 25 percent steps, not every update.

### 4A. File identity badge and hash check

The top-right corner of the viewer header always shows which exact file is open: the file name as the heading, and beside it the **last 8 characters of its SHA-256 hash**, in two groups of four. This answers "which version am I looking at?" at a glance and makes it quick to compare with a hash list from the CSP ([issue #4](https://github.com/foliolight/foliolight/issues/4)).

- The hash is computed in the background right after the file is indexed, so it never delays reading. Until it is ready, the badge reads "being worked out".
- The accessible name is the full sentence: "Open file ssp-2026-10.json, SHA-256 ending 41ab 9c03. Select to check the hash."

Selecting the badge (or pressing Ctrl+Shift+H) opens a small popover, not a blocking dialog:

```
ssp-2026-10.json                                              [x]
Aster Example Cloud > SSP          12.4 MB   Modified 2026-10-14
SHA-256  3b7e 0c55 ... 9d12 41ab 9c03                     [Copy full hash]

Compare with a hash from the provider
[ paste a hash here                                              ]
  Result: Match. This file's SHA-256 matches the hash you pasted.

Hash list in this folder: SHA256SUMS lists this file. Match.
```

Behavior:

- **Paste box.** Accepts uppercase or lowercase, spaces or line breaks inside the hash, a `sha256:` prefix, or a whole line copied from a `sha256sum` style list. It compares as soon as something is pasted. No button is needed.
- **Results**, each with an icon and text, never color alone:
  - "Match. This file's SHA-256 matches the hash you pasted."
  - "Does not match. This is not the file the hash was made from. It may be a different version, or it may have been changed. Check with the provider before relying on it."
  - "This looks like a SHA-384 (or SHA-512) hash." Foliolight computes that algorithm on request and compares.
  - "This looks like an MD5 (or SHA-1) hash. Those are too weak to rely on for this check. Ask the provider for SHA-256." The app does not compute them (ASSUMPTION A-27).
  - "That doesn't look like a hash." Shown for anything else.
- **Hash list in the folder.** If the document-type folder contains a hash list (`SHA256SUMS`, `*.sha256`, or `checksums.txt` in `sha256sum` format), the popover shows whether it lists this file and whether it matches. A hash list in the same folder only shows the file is unchanged since the list was made. It does not prove who made either one, and the popover says so in its help text.
- **Narrow wording.** The UI never says "authentic," "verified," or "genuine." A match only means the bytes are identical to what the hash describes.
- Results are kept for the session only. They are not saved, so a later check always reflects the file as it is now.
- If the file changes on disk while open, the badge shows "File changed on disk" and the hash is recomputed after reload.

### 4B. Notices when a file opens

Whether the folder's view fits this file, suggested views for a new kind of file, and plain-language error panels are specified in [opening-files](opening-files.md). They appear as a notice region between the view tabs and the content, never as blocking dialogs.

### 4C. Comparing two files

**Compare...** in the bar above the view puts the open file next to another one. It replaces the view until it is closed.

- **The other file** is the version before this one, or the one after it when this is the oldest. Another file of the folder can be picked from a list, and any other file with **Choose another file...**. A file in the cloud is downloaded only after someone agrees.
- **What is compared** is one list of records of the view at a time, or **The rest of the file**, which is everything in no list. Without a view the whole file is compared. The rest of the file, or the whole of it, can be compared up to 64 MB. Lists of records have no such limit.
- **Records are matched by the key field of the view.** Records that share a key are matched by content and then by order. Records without a key are matched by content alone, so a changed one is listed once for each file. The screen says how many of each there are.
- **Every field counts,** also those that the view does not show. The order of fields does not. A list in another order is a difference, and is described as such.
- Results are named after the files: "Only in this file" and "Only in report-2026-08.json". Nothing is called added or removed, because Foliolight does not decide which file came first.
- Choosing a record shows each field that differs, with both values side by side. The words that differ are underlined as well as colored. Text that differs only in its formatting, such as bold or a link, says so.
- **Leave out UUIDs** ignores identifiers that some tools make anew each time they write a file.
- **Show in outline** opens the record in the outline. **Back to the comparison** returns to the same place.
- JSON and YAML can be compared with each other. Other formats only with their own kind.

The comparison is not saved or exported. It says what differs, and never whether a change is right.

## 5. Schema builder

A guided, five-step flow with a live preview. Every step is a normal page, not a modal, so screen reader users can move freely.

```
Schema builder: vendor-export.json                       Step 2 of 5: Choose content
[1 Sample] [2 Content] [3 Layout] [4 Details] [5 Save]
-----------------------------------------------------------------------------------
STRUCTURE (inferred)                      | PREVIEW
[x] export                                |  Vendor export
  [x] summary        -> Fields            |  ---------------------------------
  [x] findings       -> Table (12 cols)   |  Summary
      [x] id         Column 1  (row key)  |    Generated   2026-10-01
      [x] severity   Column 2  Badge      |    Source      Example Scanner
      [x] title      Column 3             |  Findings (48)
      [ ] raw_blob   Hidden (long text)   |    ID     Severity  Title
  [ ] debug          Hidden               |    F-001  High      TLS ...
                                          |
[Back]                                      [Next: Layout]
```

| Step | What the user does |
| --- | --- |
| 1 Sample | Pick a sample file. Foliolight infers a draft or offers a matching built-in schema as a starting point. |
| 2 Content | Include or hide nodes. Choose section type: fields, table, list, cards, text. |
| 3 Layout | Reorder sections and pages, rename labels, choose table columns, sorting, grouping, and filters. Define datasets and derived categories with a rule editor (pick a field, pick an operator, pick a value). Build dashboard pages by adding tiles and charts from a list; each widget previews with real counts from the sample. |
| 4 Details | Formatters, enum labels, badges, anchors for comments, link and attachment handling (including links to other documents from the same CSP), match rules (which files this applies to), and fit rules shown in plain words ("Files must have: a list of findings, each with an ID"). |
| 5 Save | Name and ID, validation results with plain-language messages, save to user schemas, or export as a file for a pack. A "Show YAML" toggle shows the exact file. |

Sensible defaults: if the user clicks Next through every step, the result is still a usable view.

As built:

- The builder takes the place of the document. The library and the ways to other files are hidden until it is closed, so a click cannot throw away work. Closing with changes asks first. Undo and redo cover every change.
- The sample is the open file. The first step offers a draft from the file, a copy of a view made for it, or any other view. One's own view is changed in place.
- Changes show in the preview after a short pause. While a view has a mistake, the last good preview stays, and the mistake is named with the labels on screen.
- With little room, or large text, the preview and the editing side take turns.
- What the editor cannot show, such as a rule with "any" or "not", is kept as it is and can be changed in the file.
- Comments use the key of a table to know its records, so there is nothing to choose for them here.
- **Links to other files** says which field leads to which kind of document, what its values name there, and which version to open.
- Not built: typing a new match or fit rule. Rules the draft found can be taken away.
- Views made on this computer are listed in Settings, where they can be deleted.

## 5A. View packs

Settings, **Manage view packs…** opens one dialog with everything about packs (see [schema-pack](schema-pack.md)):

- **Part of Foliolight**: the bundled packs, each with what it is and is not, and a checkbox to turn it off.
- **From others**: each pack with its publisher, its views, who vouches for it, the notes of the publisher, and why it is not in use if it is not. A pack that was changed or has mistakes is listed with its folder and the first reason.
- **Shared folders** that are looked in for packs.
- **Add a pack from a folder…** shows the pack first and asks before copying it. For a pack nothing vouches for the button says **Install anyway**, and focus starts on the name of the pack, not on that button.

Trust is always an icon and words: "Verified: Example Publisher", "Approved by its hash", "Not signed. Nothing shows who made it". Keys are added and withdrawn on the command line only, because adding one is a decision for later packs too.

## 6. Comments panel

The side panel has two tabs, **Details** and **Comments (N)**. The [comments store](comments-store.md) says where comments are kept and how they are found again.

```
Details | Comments (5)                                            [x]
[+ Add comment] [Export...]
[This item (1)] [Whole document (1)] [*All (5)*]  Status [Any v]
-----------------------------------------------------------------------
On AC-2
  AC-2
  [Open] [Moderate severity]  J. Reviewer, 2026-08-03
  Clarify the frequency of privileged account reviews.
  ! The content changed since this comment, last checked in ssp-2026-07.json.
    Then  ...reviewed every quarter
    Now   ...reviewed every year
  [Go to] [Still applies] [Resolve] [Edit] [Delete...]

Elsewhere in this file
  Whole document
  [Information]  J. Reviewer, 2026-08-03
  Well organized.

Not found in this version
  SC-7
  [Open]  J. Reviewer, 2026-08-03
  ! This is not in the open version. Last seen in ssp-2026-07.json.
  [Resolve] [Edit] [Attach elsewhere...] [Delete...]
-----------------------------------------------------------------------
Comments are kept in the folder SSP, in .foliolight-comments.yaml.
Anyone who can read the folder can read them.
```

- **Add comment** (Ctrl+Alt+M) is about what is selected in the outline or in a table, or about the whole document. The first time in a library, the notice about who can read comments comes first. The first comment also asks for a name, which can be left out.
- Three buttons choose which comments are listed, and each says how many it leads to with the chosen status:
  - **This record** (**This item** in the outline): those on what is selected or on anything inside it. This is the choice at first. It is not offered while nothing is selected.
  - **Whole document**: only those about the document as a whole. The **Add comment** button then begins one about the whole document. The shortcut is always about what is selected.
  - **All**: both kinds, and those not found in this version.
- The choice stays while the file is open, and is the same in the large window. After a new comment is saved, the list turns to where it is if it would not be shown.
- "Then" and "Now" begin just before the first difference.
- **Attach elsewhere** waits until another row is selected, and then offers **Attach here** or **Attach to the whole document**. In the large window, **Attach here** is the record in front. When the window closes first, the side panel shows the comments, so that another row can be selected.
- What is being written is kept while another file is looked at, until Foliolight closes.
- When someone else changed the same comment, both versions show, with **Keep mine** and **Keep theirs**.
- The outline shows how many comments a row has. A closed row counts those inside it. The status bar shows how many there are, and how many changed or were not found.
- Tables do not mark rows that have comments. Selecting a row shows its comments in the panel.
- **Export** saves comments of the document, the system or the library as text, a table or JSON.

When the folder cannot be written to, the panel says so in a notice with what to ask for, and shows existing comments without buttons that change them:

```
! Comments are turned off for this folder
  Foliolight does not have permission to write in this folder.
  Ask the person who manages the folder for write access, or copy the
  documents to a folder you can write to.
  [Try again]
```

## 7. Updates

What is built:

- The first time, a notice above the document asks **Check for new versions of Foliolight?**, with **Check once a day** and **Do not check**. It blocks nothing, stays until it is answered, and does not come back. It is not shown when a policy decides.
- When there is a newer version, a notice names it, with **Open the download page** (in the browser) and **Remind me later** (until the next start).
- **Settings** has the switch, what the last check found and when, and **Check now**. A check that fails is said only there.

### Planned: a status indicator

It comes with **Download and verify**, which needs a release key. A small icon in the toolbar. Its tooltip is also its accessible name, so screen readers hear the same text. Clicking opens a small popover, never a blocking dialog.

| State | Icon (shape) | Tooltip and accessible name |
| --- | --- | --- |
| Disabled | Circle with slash | "Update checks are off. Turn on in Settings." (or "...managed by your organization.") |
| Not yet checked | Hollow circle | "Update check has not run yet." |
| Checking | Rotating arrows (static if reduced motion) | "Checking for updates..." |
| Up to date | Check mark | "Foliolight 1.2.0 is up to date. Checked today at 9:02." |
| Update available | Up arrow with dot | "Foliolight 1.3.0 is available. Select for details." |
| Could not check | Cloud with question mark | "Could not check for updates (no network or blocked). Foliolight works normally. Last successful check: 2026-11-02." |
| Downloading | Down arrow with progress ring | "Downloading 1.3.0: 40 percent." |
| Verified | Shield with check | "1.3.0 downloaded and verified. Select to open folder." |
| Verification failed | Shield with exclamation | "Download failed verification and was deleted. Do not use it." |

Popover for "Update available":

```
Foliolight 1.3.0 is available (you have 1.2.0)
Released 2026-11-10. Release notes: [Copy link]
[Download and verify...]   [Remind me later]   [Turn off update checks]
```

## 8. Keyboard map

| Keys | Action |
| --- | --- |
| Ctrl+O | Choose library folder |
| Ctrl+F | Find in current file |
| Ctrl+Shift+F | Filter library |
| F6 / Shift+F6 | Move between regions (toolbar, library, viewer, side panel, status bar) |
| Alt+1, Alt+2, Alt+3 | Document, Outline, Source view |
| Arrow keys | Move in trees and grids |
| Right / Left | Expand or collapse tree node |
| Home / End | First or last item |
| \* (numpad) | Expand all siblings (tree pattern) |
| Enter | Open item or activate |
| Shift+F10 or Menu key | Context menu |
| Ctrl+Alt+M | Add a comment on the selected item |
| Ctrl+G | Go to line (Source) or go to ID (Document, Outline) |
| Ctrl+Shift+H | Open the file identity and hash check popover |
| Ctrl+Shift+E | Export the focused table or chart data |
| F5 | Refresh library |
| Ctrl+Plus / Ctrl+Minus / Ctrl+0 | Zoom in, out, reset |
| Esc | Close popover or cancel operation |

All shortcuts are listed in Help and can be discovered through tooltips.

## 9. Accessibility requirements (WCAG 2.1 AA and Section 508)

### Structure and semantics

- Landmarks for every region; one `h1` per view; heading levels follow the section hierarchy so screen reader users can jump by heading.
- Library and Outline use the ARIA **treeview** pattern with roving `tabindex`. Each item sets `aria-level`, `aria-setsize`, `aria-posinset`, and `aria-expanded`, so virtualized trees still announce "item 12 of 325, level 3."
- Tables use the ARIA **grid** pattern (or native tables for short static tables) with `aria-rowcount` and `aria-rowindex` for virtualized rows, and sortable headers with `aria-sort`.
- Tabs, dialogs, menus, and popovers follow the ARIA Authoring Practices patterns, with focus trapping only in true modal dialogs.

### Virtualization and screen readers

Virtualized content is only partly in the DOM, so screen reader "browse mode" cannot read off-screen items. Mitigations:

- Position attributes as above.
- "Jump to" section links and Go to ID.
- Table pages of 50 rows with an explicit "Load more" button rather than infinite scroll.
- An "Accessible full list" option for any table under 5,000 rows that renders every row without virtualization.

### Visual

- Text contrast at least 4.5:1, large text and UI components at least 3:1, in light and dark themes.
- Windows high contrast themes supported through the CSS `forced-colors` media query; system colors used, no information carried by background images.
- No information conveyed by color alone (badges have text and icon shape).
- Works at 200 percent zoom and at 400 percent with reflow for the viewer (panels stack vertically). Honors Windows text scaling.
- Visible focus indicator on every interactive element, at least 2 CSS pixels and 3:1 contrast.
- Respects reduced motion settings.

### Interaction

- Everything operable by keyboard with no keyboard traps.
- No time limits. Long operations are cancellable.
- Errors identified in text with suggestions (for example, schema validation messages with line and column).
- Live regions: polite for progress and background states; assertive only for errors that stop an action the user just started.
- Target size at least 24 by 24 CSS pixels for pointer targets where practical.

### Testing and reporting

| Check | When |
| --- | --- |
| axe-core automated checks on every component story and end-to-end page | Every pull request |
| Keyboard-only walkthrough script | Every release candidate |
| Narrator (Windows built-in), NVDA (latest), JAWS (latest available to testers) with Edge WebView2 | Every minor release |
| Windows high contrast themes and 200 and 400 percent zoom | Every minor release |
| Accessibility Conformance Report (VPAT 2.x, Section 508 edition) | Published at 1.0 and updated each minor release |

Known risk: JAWS licenses are not free. ASSUMPTION A-23: partners or agencies will provide JAWS testing; otherwise the ACR documents NVDA and Narrator results only.
