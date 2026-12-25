# Packs from providers

View packs that providers offer to the project, to ship with later releases.
**Being listed means a pack follows the format.** It does not mean the project
endorses it, its publisher or anything its views show. There are none yet.

## Layout

```
packs/providers/<publisher>/<name>/
  pack/       the view pack, as described in docs/community/provider-views.md
  samples/    made-up files that the views are for
```

The folder names are the pack's `metadata.id`: `<publisher>/<name>`.

## What is checked

`scripts/check` checks every pack here, and the template:

- the pack passes `foliolight-cli pack validate`,
- its id is the name of its folders,
- its license is `Apache-2.0`, `MIT`, `CC0-1.0`, `CC-BY-4.0`, `BSD-2-Clause`
  or `BSD-3-Clause`,
- there is at least one sample, every view fits one of the samples, and each
  table of a view gets rows from one of them,
- the samples and the pack hold no real-looking addresses, emails or phone
  numbers (only `example.com` and the other reserved ranges).

A person still reads every pack: no check can tell whether a value is made up.

To offer a pack, follow
[the guide](../../docs/community/provider-views.md) and use the
[pull request checklist](../../.github/PULL_REQUEST_TEMPLATE/provider-pack.md).
