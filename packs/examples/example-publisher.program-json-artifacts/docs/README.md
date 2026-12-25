# Example program files

A small pack to copy from, for a program that publishes a JSON Schema for its
files. The format is invented. Open `docs/sample-notice.json` to see the view.

- `structure/` holds a copy of the published schema. Foliolight recognizes
  files by it and says where a file differs from it.
- The address in `$schema` is only compared as text. Nothing is downloaded.
