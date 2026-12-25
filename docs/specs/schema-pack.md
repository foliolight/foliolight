# Specification: Schema Pack v1

Status: Draft v0.1. Spec ID: `foliolight/schema-pack/v1`.

## 1. Purpose

A schema pack lets an industry partner, agency, or community member publish ready-made view schemas for a package format. An agency drops a pack into a folder (or installs it with the CLI) and gets a ready-made view.

**Packs never contain executable code.** They contain only data files from a strict allowlist.

## 2. Layout

A pack is a folder. Partners can publish it as a zip, which users extract first. Foliolight installs from the folder.

```
example-publisher.oscal-ssp-compact/
  pack.yaml                 Manifest (required)
  schemas/
    ssp-compact.view.yaml
    poam-compact.view.yaml
  structure/
    vuln-report-1.2.schema.json   Optional published schema for the structure check
  docs/
    README.md               Plain Markdown shown in the pack details screen
  SHA256SUMS                Hash of every file except SHA256SUMS and its signature (required)
  SHA256SUMS.minisig        Detached minisign signature over SHA256SUMS (optional)
```

### Allowed file types

| Extension | Purpose |
| --- | --- |
| `.yaml`, `.yml`, `.json` | Manifest, view schemas, and published JSON Schema files used for the informational structure check (`*.schema.json`) |
| `.md`, `.txt` | Documentation (rendered without raw HTML) |
| `.png` | Documentation images. They count towards the size of the pack and are not shown in Foliolight |
| `SHA256SUMS`, `SHA256SUMS.minisig` | Integrity and signature |

Any other file, any symlink, any hidden file, or any path outside the pack folder causes the pack to be **rejected**.

### Limits

| Limit | Default |
| --- | --- |
| Total pack size | 5 MB |
| Number of files | 200 |
| Manifest, and each view | 1 MB |
| Packs from outside, in all | 200 |
| Time for shared folders | 10 seconds. Packs not checked by then are listed and not used |
| Folder depth | 4 |

## 3. Manifest

```yaml
apiVersion: foliolight/schema-pack/v1
kind: SchemaPack
metadata:
  id: example-publisher/oscal-ssp-compact   # publisher/name, lowercase, [a-z0-9-]; no Windows device names such as con
  name: Compact OSCAL views
  version: 2.1.0                            # semantic version
  description: Shorter SSP and POA&M views for quick reviews.
  license: Apache-2.0                       # SPDX identifier, must pass dependency policy
  publisher:
    name: Example Publisher
    url: https://example.com                # display only, never fetched
    contact: security@example.com
  provenance:
    sourceRepository: https://example.com/packs/oscal-ssp-compact
    commit: 3f2c9a1
    builtAt: 2026-10-01T12:00:00Z
requires:
  foliolight: ">=1.0.0, <2.0.0"
  viewSchemaApi: foliolight/view-schema/v1
formats:                      # optional: formats to recognize from their top-level fields
  - id: vuln-report
    name: Vulnerability report
    file: structure/vuln-report-1.2.schema.json   # needs an $id
schemas:
  - path: schemas/ssp-compact.view.yaml
  - path: schemas/poam-compact.view.yaml
signing:
  keyId: "0123456789ABCDEF"   # minisign key ID, illustrative placeholder
```

Rules:

- Every schema's `metadata.id` must start with the pack's `publisher/` namespace.
- A view matches a listed format with the rule `structure: <format id>` (see [view-schema](view-schema.md#4-match-rules)).
- A format may also name an XML Schema for its XML form with `xml: <file>`. It is used for the [informational structure check](opening-files.md#4-informational-structure-check). Only the packs that come with the app carry one: `.xsd` is not an allowed file type in an installed pack.
- The `publisher` segments `builtin`, `foliolight` and `local` are reserved.

## 4. Namespacing, versions, and conflicts

- Schema IDs are globally unique as `publisher/name`. Two packs cannot define the same schema ID, the same format ID, or the same published schema (`$id`) with different content. Installing a second pack that does is rejected. In a drop folder, the second one is listed and not used.
- Several versions of one pack can be installed side by side. The highest compatible version is active. To go back to an older one, remove the newer one.
- When schemas from different packs match the same file, [view schema precedence](view-schema.md#10-precedence-and-selection) applies, and the user can choose with **View as** or bind a schema permanently.

## 5. Installation and discovery

- Installed packs live in `<config dir>/packs/<publisher>/<name>/<version>/`. See [app-config](app-config.md#2-config-location) for the config directory.
- **Drop folders**: the config can list folders (for example, a shared team folder) that are scanned for packs at startup. Packs there are validated and verified like installed packs but are never modified. Signed and pinned packs are used at once. An unsigned one is listed and not used until the user installs it, because anyone who can write to the folder could have put it there.
- Installation copies the pack after validation and hash verification. Exactly the bytes that were checked are written, and if the pack changed after the user was shown it, nothing is. It never runs anything.
- Every pack is checked again each time the views are loaded. One that was changed stops being used and is listed with the reason.

## 5A. Packs that come with a package

A provider can ship one pack inside its package, in a folder named `foliolight-views`. The guide for making one is [provider-views](../community/provider-views.md).

- **Where it is looked for.** In the folder of the opened file, then in each folder above it up to the folder of the system (for a file opened on its own, only its folder). For a file in a zip archive, first inside the archive, from the folder of the file to the top. The first `foliolight-views` found is the only one used, also when it is a link or holds something a pack may not have: then it is refused, and no other is looked for. Capitals in the name do not matter in a zip, or on Windows and macOS.
- **Offered, not applied.** The views that match the file are offered as **Suggested by the provider**, and used only when the reviewer chooses one, for that file. A folder cannot be bound to one, and the view builder does not change one. To keep the views, the reviewer installs the pack (Section 5), for which a zip is extracted first.
- **The same checks** as every pack: files, names, limits, hashes, signature, revoked keys, and `allowUnsignedPacks: false`. It is also refused when it defines what a pack in use or a bundled pack defines, and when it has the id of an installed pack and neither a trusted signature nor an approval, because anyone can give a pack any id. A refused pack is not offered, and the reason is shown with the place of the first mistake. A pack already installed, byte for byte, is not offered again.
- A view from a package has its own id, which starts with `provider:` and part of the hash of the pack, so it is never taken for an installed view, or for an earlier state of the same pack.
- Files and folders that reading would download from the cloud are not read, and the pack is refused with that reason. A zip in the cloud is not opened to look, and then no pack is looked for elsewhere.
- The files of a `foliolight-views` folder are listed as attachments, not as documents.

## 6. Trust model

| Trust level | Meaning | UI treatment |
| --- | --- | --- |
| Built-in | Ships inside Foliolight. | No badge |
| Signed and trusted | `SHA256SUMS.minisig` verifies against a key in the user's or admin's trust store. | "Verified: example-publisher", the name the key is trusted for, not the name the pack gives itself |
| Hash-pinned | No trusted signature, but the hash of `SHA256SUMS` matches an entry in the trust store (useful for agency-vetted packs). | "Approved by its hash" |
| Unsigned | Hashes match `SHA256SUMS` but nothing vouches for the publisher. | Warning badge; installation requires `--allow-unsigned` or explicit confirmation |

Any hash mismatch means the pack is **rejected**, regardless of trust level.

### Trust store

```yaml
apiVersion: foliolight/trust/v1
kind: TrustStore
keys:
  - publisher: example-publisher
    keyId: "0123456789ABCDEF"
    publicKey: "RW...illustrative-placeholder..."
    addedAt: 2026-10-02T09:00:00Z
    status: active            # active | revoked
pinnedPacks:
  - id: example-publisher/oscal-ssp-compact
    version: 2.1.0
    sha256sums: 9b1d...e2       # SHA-256 of the SHA256SUMS file
    keyId: "0123456789ABCDEF"   # the key its signature named, if it had one
```

- The trust store lives in the config directory. An admin can preseed it in the policy location and lock it (see [app-config](app-config.md#5-admin-policy)).
- A key vouches only for the publisher it was added for.
- A key with `status: revoked` causes all packs signed with it to stop being used, with the reason shown. They cannot be installed, not even with `--allow-unsigned`. A key revoked by the user or by the administrator is revoked, whatever the other one says, and cannot be added again for any publisher. A pack whose signature names a revoked key is refused also when the signature is damaged, and an approval by hash ends when the key the pack was signed with is revoked, also when the signature was deleted.
- A `trust.yaml` that cannot be read may name revoked keys, so no pack from outside is used until it is corrected.
- `pack install --trust-key` trusts the key only if the pack is signed with it and was installed.
- When policy sets `allowUserKeys: false`, keys and pins the user added do not count. A policy file that is there and is empty, cannot be read, has another `apiVersion`, or names a `preseedFile` that cannot be read allows no user keys and no unsigned packs.
- Signatures use minisign (Ed25519) by default (ASSUMPTION A-17). Sigstore is a community open question.

### Bundled packs

A bundled pack ships inside Foliolight and is a normal pack in every other respect: same layout, validation, hashing, and precedence. Bundled packs use the reserved `foliolight/` namespace, the built-in trust level, and a `PROVENANCE.yaml` listing the source URL, retrieval date, and SHA-256 of every third-party file they copy. CI fails if a copied file's hash differs from its entry. Each bundled pack has an on/off setting that policy can lock (see [app-config](app-config.md#3-settings-file)). The first one is [the FedRAMP JSON schema pack](bundled-program-schemas.md).

## 7. What "no code" means, enforced

- File type allowlist and structural validation (Section 2).
- Schemas use only the fixed formatter list and FPath, which has no functions or expressions.
- Markdown documentation renders with raw HTML disabled and no remote images.
- URLs in manifests are display-only and never fetched.

## 8. Validation

`foliolight-cli pack validate <folder>` checks the layout, allowlist, limits, manifest schema, every view schema, namespace rules, `SHA256SUMS`, and the signature if present. It reports the resulting trust level.

## 9. Publishing guidance for partners

1. Start from `packs/examples/` in the Foliolight repository.
2. Keep views vendor-neutral where possible, and name extension properties clearly.
3. Publish the pack source in a public repository with tagged releases.
4. Run `foliolight-cli pack hash <folder>` to write `SHA256SUMS`. The output of `sha256sum` or `shasum -a 256` has the same form.
5. Sign `SHA256SUMS` with a minisign key, publish the public key on the partner's own site and in the pack README, and keep the secret key offline.
6. Run `foliolight-cli pack validate` in CI.

Curated pack listings and governance are discussed in [open questions](../community/open-questions.md#5-schema-pack-governance).
