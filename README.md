# Foliolight

A free, fully local, open-source viewer that turns machine-readable security packages into something a human can read, filter, and review.

Think of it as a "PDF reader for machine-readable authorization packages."

> **Status: early version, for trying out.** It has had little testing by people, and no outside security review. The plan and specifications are in [docs/PLAN.md](docs/PLAN.md). Feedback is welcome.

**[Download and run it](#download-and-run)** on Windows or a Mac. Nothing to install, and no administrator rights needed.

![A vulnerability report shown as a dashboard: counts of records, how many are overdue, and a chart by current rating](docs/images/dashboard.png)

*All data in these pictures is made up.*

## Why the name

**Foliolight** joins two words:

- **Folio**: a collection of pages or documents. An authorization package is a folio: plans, assessment results, remediation records, and attachments.
- **Light**: shining a light on the package so you can read what is inside. It also describes the tool: light, fast, and local.

## Why it exists

Machine-readable authorization packages (for example, OSCAL in JSON, XML, or YAML) are better for automation, but they are hard for people to read. Agency reviewers who manage packages from many cloud service providers need one consistent, vendor-neutral way to open any provider's package and review it.

Foliolight is a **stopgap and a demonstration**. It shows how much easier review becomes with modern packages, so agencies can ask more of the tools they buy. It is not a product, has no revenue plan, and is not meant to be maintained forever.

## What it does

- Browses a folder of packages arranged by provider and document type. Listing reads only names. Opening a document type reads the start of each of its files, for the date, and new folders are sampled to suggest a view.
- Shows JSON, XML, YAML, CSV and XLSX files as an outline, the source, or a document with tables and charts. It has views for the six OSCAL document types, and for SARIF, CycloneDX, SPDX and JSON Web Key Set files. It also shows Markdown files and reads zip archives.
- Lets you build your own views for other files, and load view packs from others, signed or not. A pack of views for the JSON schemas that FedRAMP publishes comes bundled, copied from the public schema repository, and can be switched off. Those schemas are suggested formats. Foliolight is not affiliated with or endorsed by FedRAMP.
- Says where a file differs from its published structure, for information only.
- Compares two versions of a file.
- Keeps your comments beside the files, and finds their places again in a newer version.
- Exports tables and chart numbers to XLSX or CSV.
- Shows embedded images, and opens attachments and linked files in your usual application after asking.
- Has a command line for scripts: [docs/specs/cli.md](docs/specs/cli.md).
- Says when there is a newer version, if you want it to.

![Comments on a plan of action, with one marked as written about content that has changed since](docs/images/comments.png)

## Download and run

These links always lead to the newest release. If one says "Not Found", the first release is not published yet.

| Computer | Download |
| --- | --- |
| Windows, most PCs (Intel or AMD) | [foliolight-windows-x64.zip](https://github.com/foliolight/foliolight/releases/latest/download/foliolight-windows-x64.zip) |
| Windows on ARM | [foliolight-windows-arm64.zip](https://github.com/foliolight/foliolight/releases/latest/download/foliolight-windows-arm64.zip) |
| Mac with Apple silicon (M1 or later), macOS 13 or later | [foliolight-macos-arm64.dmg](https://github.com/foliolight/foliolight/releases/latest/download/foliolight-macos-arm64.dmg) |
| SHA-256 of each file | [SHA256SUMS](https://github.com/foliolight/foliolight/releases/latest/download/SHA256SUMS) |

All releases are on the [Releases page](https://github.com/foliolight/foliolight/releases). Foliolight is not signed with a paid certificate, so Windows and macOS may warn you the first time. The SHA-256 shows that a download arrived whole. It comes from the same place as the download, so it does not prove who made it.

### Windows

By hand: download the zip, right-click it, choose **Extract All**, and open `foliolight.exe` in the new folder. If Windows says it protected your PC, choose **More info**, then **Run anyway**. A computer managed by an organization may not allow that.

Or paste this into PowerShell. It picks the right file, compares it with the published SHA-256, unpacks it in Downloads, and starts it:

```powershell
& {
  $ErrorActionPreference = "Stop"
  $ProgressPreference = "SilentlyContinue"
  [Net.ServicePointManager]::SecurityProtocol = "Tls12"
  $from = "https://github.com/foliolight/foliolight/releases/latest/download"
  $arch = if ($env:PROCESSOR_ARCHITECTURE -eq "ARM64") { "arm64" } else { "x64" }
  $file = "foliolight-windows-$arch.zip"
  Set-Location "$HOME\Downloads"
  Invoke-WebRequest "$from/$file" -OutFile $file -UseBasicParsing
  Invoke-WebRequest "$from/SHA256SUMS" -OutFile SHA256SUMS -UseBasicParsing
  Invoke-WebRequest "$from/latest.json" -OutFile latest.json -UseBasicParsing
  $hash = (Get-FileHash $file).Hash
  if (-not (Select-String -Path SHA256SUMS -Pattern "^$hash  $file$")) { throw "The download does not match. Do not use it." }
  $version = (Get-Content latest.json -Raw | ConvertFrom-Json).version
  Expand-Archive $file -DestinationPath Foliolight -Force
  Start-Process "Foliolight\foliolight-$version-windows-$arch\foliolight.exe"
}
```

It needs the Microsoft Edge WebView2 runtime, which Windows 11 includes.

### Mac

By hand: open the `.dmg`, drag **Foliolight** to **Applications**, and open it. If macOS says it cannot check the app, open **System Settings**, **Privacy & Security**, scroll down, and choose **Open Anyway**.

Or paste this into Terminal. It opens the disk image only if it matches the published SHA-256:

```sh
from=https://github.com/foliolight/foliolight/releases/latest/download
cd ~/Downloads &&
curl -fLO "$from/foliolight-macos-arm64.dmg" &&
curl -fLO "$from/SHA256SUMS" &&
grep 'foliolight-macos-arm64.dmg$' SHA256SUMS | shasum -a 256 -c &&
open foliolight-macos-arm64.dmg
```

Then drag **Foliolight** to **Applications**.

### Updates

The first time, Foliolight asks whether it may check for new versions once a day. It stays off until you say yes. The check asks GitHub for the newest version number. When there is a newer one, Foliolight shows a notice with a button to the download page. It never downloads or installs anything itself.

To update, close Foliolight and follow the steps above again. Your settings are kept elsewhere and stay, unless you turned on portable mode on Windows: then copy `foliolight.portable` and the `data` folder into the new folder. You can turn the check on or off in **Settings**.

### If you are helping to test it

Open your own packages in it, and [open an issue](https://github.com/foliolight/foliolight/issues/new/choose) for whatever is wrong, missing or hard to read. Useful to know:

- the version, at the bottom of **Settings**, and your Windows or macOS version
- the kind of file, its size, and which view was on
- what you expected, and what you saw

Issues are public. **Do not attach your files, or pictures that show what is in them.** If the problem needs an example, make a small one with invented content.

## Build it from source

You need [Rust](https://rustup.rs) (current stable), [Node.js](https://nodejs.org) 22.12 or newer, and on Windows the Microsoft C++ build tools and the WebView2 runtime.

```sh
cd app
npm ci --ignore-scripts
npm run build
cd ..
cargo run --release -p foliolight --features tauri/custom-protocol
```

In the window, choose **Choose a folder...** and pick `fixtures/library`, a made-up set of packages.

The command line:

```sh
cargo run --release -p foliolight-cli -- detect "fixtures/library/Aster Example Cloud/SSP/ssp-2026-10.json"
```

`scripts/package` builds what is handed out, with the license notices, a list of what is inside, and checksums: a portable zip with both programs for Windows, and on a Mac a disk image with `Foliolight.app` and the command line (Apple silicon only). Nothing is signed with a key. A Mac will say it cannot check the app, and it has to be allowed in System Settings, under Privacy & Security.

## What it will never do

- Send your data anywhere. No telemetry, no analytics, no accounts, no cloud features.
- Make any network connection except an optional update check, which is off until you say yes.
- Run in the background, install services, or start automatically.
- Modify, move, or delete the package files you review.
- Run code from packages or view packs.

## Disclaimer

Foliolight is provided "as is," without warranty of any kind. It is not an official government product, is not endorsed by any government agency or program, and is not a substitute for official review of any authorization package. See the [LICENSE](LICENSE) file for the full warranty disclaimer and limitation of liability.

## Documentation

| Document | Contents |
| --- | --- |
| [Project plan](docs/PLAN.md) | Vision, scope, architecture, technology choice, roadmap, risks, assumptions |
| [Specifications](docs/specs/) | Library convention, formats, view schemas, opening files and checks, export, bundled program schemas, schema packs, comments, configuration, CLI, UI |
| [Threat model](docs/security/threat-model.md) | Security analysis and controls |
| [Release plan](docs/release/release-and-distribution.md) | Signing, distribution, and updates |
| [Test strategy](docs/testing/test-strategy.md) | Synthetic packages, hostile inputs, performance, accessibility |
| [Performance](docs/testing/performance.md) | Measured times and memory |
| [IT administrator guide](docs/release/it-administrator-guide.md) | What it writes, policy, allowlisting, removal |
| [Open questions](docs/community/open-questions.md) | Decisions we would like the community to weigh in on |
| [Licensing and governance](docs/community/licensing-and-governance.md) | License choice, contribution terms, trademark, dependency policy |

## Contributing

Contributions are welcome from anyone acting in good faith. Please read [CONTRIBUTING.md](CONTRIBUTING.md) and the [Code of Conduct](CODE_OF_CONDUCT.md). To check a change, run `scripts/check`. Commits must be signed off under the [Developer Certificate of Origin](DCO) (`git commit -s`). No separate agreement is required.

**Never attach real package data to issues or pull requests.** Use the synthetic samples instead.

To report a security issue, see [SECURITY.md](SECURITY.md).

## License

Licensed under the [Apache License, Version 2.0](LICENSE). Copyright The Foliolight Contributors. The license does not grant rights to the Foliolight name or logo; see [TRADEMARKS.md](TRADEMARKS.md).
