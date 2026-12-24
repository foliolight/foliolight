# Foliolight

A free, fully local, open-source viewer that turns machine-readable security packages into something a human can read, filter, and review.

Think of it as a "PDF reader for machine-readable authorization packages."

> **Status: early build, not released.** There is no official release, and it has had little testing on Windows, which it is meant for. The plan and specifications are in [docs/PLAN.md](docs/PLAN.md). Feedback is welcome.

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

The update check in the plan is not built.

![Comments on a plan of action, with one marked as written about content that has changed since](docs/images/comments.png)

## Try it

There is no official release yet. To build it from source you need [Rust](https://rustup.rs) (current stable), [Node.js](https://nodejs.org) 22.12 or newer, and on Windows the Microsoft C++ build tools and the WebView2 runtime.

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
- Make any network connection except an optional update check that you can turn off. (That check is not built, so today it makes none.)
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
