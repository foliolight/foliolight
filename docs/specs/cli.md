# Specification: Command-Line Interface

Status: Draft v0.1.

Everything here is built.

## 1. Overview

`foliolight-cli.exe` is a console program that ships in the same zip as the GUI and uses the same `foliolight-core` library. It exists so administrators and reviewers can script library setup, schema work, pack management, and comment export.

Design rules:

- **Never interactive.** Commands never prompt, so scripts can run unattended. Where the GUI asks first, the command has an option that says yes, such as `--force` or `--allow-unsigned`.
- **Machine-readable output** with `--json`, using a stable envelope (Section 3).
- **Documented exit codes** (Section 4).
- **Same rules as the GUI.** The CLI cannot bypass policy, launch files, or write to package files.
- **No network**, except `update check`, which follows the same settings and policy as the GUI.

## 2. Global options

| Option | Meaning |
| --- | --- |
| `--config <path>` | Use a specific config file (same resolution as the GUI) |
| `--json` | Print only the JSON envelope to stdout. Warnings and errors are inside it. Usage errors go to stderr with exit code 2 |
| `--quiet` | Errors only |
| `--version` | Print the version |
| `--help` | Help for any command |

Output has no color, so there is no option to turn it off.

## 3. JSON envelope

```json
{
  "schema": "foliolight/cli-output/v1",
  "command": "library verify",
  "ok": false,
  "data": { },
  "warnings": [
    { "code": "LIB_UNMAPPED_FOLDER", "message": "Folder is not mapped to a document type", "path": "Cobalt Example Systems/Misc 2" }
  ],
  "errors": [
    { "code": "LIB_FILE_TOO_LARGE", "message": "File exceeds the 512 MB limit", "path": "Cobalt Example Systems/SAR/sar-full.xml" }
  ]
}
```

- Paths are relative to the library root unless the command works on an arbitrary file.
- Control characters in file names and messages are replaced in text output, so a file name cannot control the terminal.
- Error and warning `code` values are stable and documented; `message` text may change.

## 4. Exit codes

| Code | Meaning |
| --- | --- |
| 0 | Success (warnings allowed) |
| 1 | General error |
| 2 | Usage error (bad arguments) |
| 3 | Validation failed (schema, pack, library) |
| 4 | Integrity or signature verification failed |
| 5 | Not found (file, library, pack) |
| 6 | Denied by policy |
| 7 | Not writable (for commands that write) |
| 10 | Update available (only with `update check --exit-code`) |

## 5. Commands

### library

```
foliolight-cli library add <path> [--name <name>] [--id <id>]
foliolight-cli library list
foliolight-cli library remove <id>
foliolight-cli library init <id> [--force]
foliolight-cli library verify [<id>]
```

- `add` registers a folder in the config. It does not write to the folder. Adding a folder that is already there changes nothing and exits with 0, so a script can run twice.
- `remove` takes the library out of the settings, with the views and versions chosen for its folders. Its files stay.
- `init` writes a starter `foliolight-library.yaml` to the library root. It refuses if one exists (exit code 7) unless `--force` is given. `--force` keeps a copy, `.bak`, then `.bak2` and so on.
- `add` and `remove` exit with 6 when policy sets the libraries.
- `verify` runs the checks in [library-convention](library-convention.md#12-validation).

```
> foliolight-cli library add "D:\Packages" --name "Agency packages" --id main
Registered library "Agency packages" (main) at D:\Packages

> foliolight-cli library verify main --json
{ "schema": "foliolight/cli-output/v1", "command": "library verify", "ok": true,
  "data": { "csps": 3, "documentTypes": 14, "files": 2214, "unmapped": 1, "sidecars": 2, "orphanedComments": 3 },
  "warnings": [ ... ], "errors": [] }
```

### csp

```
foliolight-cli csp scaffold <library-id> <csp-name> [--types SSP,SAP,SAR,POAM,Other]
foliolight-cli csp list <library-id>
```

`scaffold` creates the CSP folder and the document-type folders. It never overwrites or removes anything and reports which folders already existed. A folder that the library's rules already map to a type counts as that type, so `System Security Plan` is not joined by a second `SSP`. The name and the types are checked before anything is made, and nothing is made through a link.

```
> foliolight-cli csp scaffold main "Delta Example Services"
Created: Delta Example Services/SSP, Delta Example Services/SAP, Delta Example Services/SAR, Delta Example Services/POAM, Delta Example Services/Other
```

### detect

```
foliolight-cli detect <file>
```

Reports the format, the OSCAL model and version, the known format the file matches or looks like (with its differences), which views fit it, and the one that would be chosen. A view saved for the file's folder is chosen over the others, as in the app.

```
> foliolight-cli detect "D:\Packages\Aster Example Cloud\SSP\ssp-2026-10.json"
Format:  JSON
OSCAL:   System Security Plan 1.1.2
Matches: OSCAL System Security Plan
Views:   builtin:oscal/ssp 1.0.0 (would be used)
```

`detect --fit` also runs the quick fit check and the informational structure check from [opening-files](opening-files.md) and reports new, missing, and required fields. Both are information only and do not change the exit code. The structure check is for JSON, YAML and OSCAL XML files.

### hash

```
foliolight-cli hash <file>... [--algorithm sha256|sha384|sha512] [--expect <hash>] [--sums <SHA256SUMS>]
```

- Prints the hash of each file in `sha256sum` format, so the output can be compared with a hash list from the CSP.
- `--expect` compares with a hash the user supplies. It accepts uppercase or lowercase, spaces, a `sha256:` prefix, or a full `sha256sum` line. Exit code 0 on match, 4 on mismatch.
- A hash weaker than SHA-256 is refused, with exit code 2.
- `--sums` checks every listed file against a hash list file. A listed path that leaves the list's own folder, by name or through a link, is refused. Files in the list that are missing are reported.
- The wording mirrors the app: "matches the hash you supplied," never "authentic" or "verified as genuine."

```
> foliolight-cli hash "D:\Packages\Aster Example Cloud\SSP\ssp-2026-10.json" --expect 9F2C...41AB
Match: SHA-256 of ssp-2026-10.json matches the hash you supplied.
```

### export

```
foliolight-cli export <file> --dataset <id> [--view <schema-id>] [--filter <field>=<value>]... [--sort <field>[:desc]] [--columns visible|all] [--raw] --format csv|xlsx --out <path> [--no-about] [--force] [--yes]
```

Exports a dataset from a file using the same engine, column labels, and safety rules as the app (see [export](export.md)). Without `--view`, the view that the app would choose is used. A CSV file without a view has its plain table, with the dataset `rows`.

- All records of the dataset are exported, with the columns and the order of its table in the view. When several tables show the dataset, the first one without a filter of its own is used.
- `--filter` with nothing after `=` means not stated. The same field again adds a value, and another field narrows further. A field or dataset that does not exist is an error that lists those that do.
- An existing file is not replaced unless `--force` is given, and never inside a library. Saving inside a library needs `--yes`, because the folder may be synced to others.
- A CSV gets its `.about.txt` unless `--no-about` is given.
- Exit code 7 if the output location is not writable, and 6 when `export.enabled` is off.

### schema

```
foliolight-cli schema infer <sample-file> --out <schema.view.yaml> [--id <publisher/name>] [--install]
foliolight-cli schema validate <schema-file>... [--strict]
foliolight-cli schema list
foliolight-cli schema show <schema-id>
```

- `infer` writes a draft view schema using the [inference algorithm](view-schema.md#11-inference-algorithm-schema-builder-and-schema-infer). Without `--id` the id is `local/` and the name of the file. `--install` also adds it to the user's own views. It never replaces a file or a view that exists (exit code 7).
- `list` shows the views in use, and those that cannot be used as warnings. `show` prints the file of a view as YAML.
- `validate` exits with 3 when any file fails, and with `--strict` when there are warnings. It checks each file the way the app does when it reads a view, and against [the JSON Schema for views](../../schemas/spec/view-schema-v1.schema.json). A view may build on an installed view or on another file given on the same command line.

```
> foliolight-cli schema infer samples\vendor-export.json --out vendor.view.yaml --id my-agency/vendor-export
Drafted 4 sections, 2 tables (7 and 5 columns). Wrote vendor.view.yaml

> foliolight-cli schema validate vendor.view.yaml
vendor.view.yaml: valid (1 warning)
  line 42, column 9: "colour" is not known here and is ignored. [/colour]
```

### pack

```
foliolight-cli pack validate <pack-folder>
foliolight-cli pack hash <pack-folder>
foliolight-cli pack install <pack-folder> [--trust-key <key.pub>] [--allow-unsigned]
foliolight-cli pack list
foliolight-cli pack verify [<pack-id>]
foliolight-cli pack remove <pack-id> [--version <version>]
foliolight-cli trust add-key <key.pub> --publisher <publisher>
foliolight-cli trust revoke-key <key-id>
foliolight-cli trust pin <pack-folder>
```

- `install` validates, verifies hashes and signature, and copies the pack. Unsigned packs require `--allow-unsigned` and may be blocked by policy (exit 6).
- `hash` writes `SHA256SUMS` for a pack you are making.
- `--trust-key` trusts the key for the publisher named by the pack, as `trust add-key` does. Take the key from the publisher's own site, not from the folder the pack came in.
- An unsigned pack without the flag, a changed file, and a revoked key exit with 4. A pack with mistakes exits with 3.
- `verify` rechecks installed packs and drop-folder packs against their hashes and the trust store.

```
> foliolight-cli pack install packs\example-publisher.oscal-ssp-compact
Signature verified: example-publisher.
Installed example-publisher/oscal-ssp-compact 2.1.0
```

### comments

```
foliolight-cli comments list <library-id> [--csp <name>] [--type <doc-type>] [--state attached|changed|orphaned] [--status open|resolved|accepted-risk|info]...
foliolight-cli comments export <library-id> [--csp <name>] [--type <doc-type>] [--status ...]... --format md|csv|json --out <file> [--excerpts]
```

The CLI reads comments but does not create or edit them in v1 (comment authoring is a GUI activity).

- The state is the one in the newest version. `attached` includes comments whose place moved. `list` prints one line for each comment, and "not checked" when the document could not be read.
- `--csp` is the name of the system's folder. One that does not exist exits with 5.
- `--excerpts` also writes the text that was kept from the documents.
- `export` never replaces a file (exit code 7).
- A folder or a comments file that cannot be read is an error with exit code 1. The rest is still listed or written.

```
> foliolight-cli comments export main --csp "Aster Example Cloud" --status open --format csv --out aster-open.csv
Exported 17 comments to aster-open.csv
```

### config

```
foliolight-cli config path
foliolight-cli config get <key>
foliolight-cli config set <key> <value>
foliolight-cli config validate
```

- Keys are written with dots, such as `ui.theme` or `bundledPacks.foliolight/fedramp-json.enabled`. A key that does not exist exits with 5, a value that cannot be used with 2.
- `set` on a policy-locked key exits with 6. Libraries and the views chosen for folders are not set this way.
- `set` does not save when the settings file has another mistake, because that part would be lost (exit code 3).

### update

```
foliolight-cli update check [--exit-code]
foliolight-cli update verify <downloaded-zip> [--sums <SHA256SUMS>] [--sig <SHA256SUMS.minisig>] [--key <release.pub>]
```

- `check` asks GitHub for the newest version, following the same settings and policy as the GUI. While `updates.check` is off it uses no network, says so, and exits with 6. Without an answer it exits with 1. With `--exit-code` it exits with 10 when there is a newer version.
- `verify` works fully offline. It checks the zip against `SHA256SUMS` and the signature against the release public keys embedded in the binary. This is the supported way for air-gapped agencies to validate a release transferred on approved media.
- The project has no release key yet, so no key is embedded. Without `--key`, `verify` compares the hash, says that the signature was not checked, and exits with 4. It never reports success from a hash alone, because whoever changed the zip could change the list too.

```
> foliolight-cli update verify E:\transfer\foliolight-1.2.0-windows-x64.zip
SHA-256 matches E:\transfer\SHA256SUMS
The signature is from the release key 6B1F0A93C2D4E875
Version 1.2.0
```

### doctor

```
foliolight-cli doctor
```

Reports the version, the mode (portable or per-user), the settings file, the policy file and the settings it locks, settings that could not be used, whether the network is used (only for update checks), the WebView2 runtime version or that it was not found (on Windows), and whether each library can be read.

## 6. Scripting example

```powershell
# Register a library, scaffold a new CSP, install an approved pack, and verify everything.
$cli = "C:\Tools\Foliolight\foliolight-cli.exe"
& $cli library add "\\fileserver\ato\Packages" --id ato --name "ATO packages"
& $cli csp scaffold ato "Delta Example Services"
& $cli pack install "\\fileserver\ato\packs\example-publisher.vuln-report-dashboard"
$result = & $cli library verify ato --json | ConvertFrom-Json
if (-not $result.ok) { exit 3 }
```
