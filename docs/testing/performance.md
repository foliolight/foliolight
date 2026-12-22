# Performance Measurements

Budgets are in the [test strategy](test-strategy.md#6-performance-budgets). These are measured results, each labelled with the machine it ran on. None of them come from the reference machine in ASSUMPTION A-24 (4-core laptop, 8 GB RAM), so none of them prove a budget is met there.

Reproduce with:

```
cargo run --release --example measure -- <folder> 200
```

## Phase 0: large files, core only

Generated files of 200 MB, read from local SSD shortly after being written, so the operating system file cache was warm. These times cover the core, not the user interface.

| Step | JSON (1,634,313 rows) | XML (1,505,903 rows) |
| --- | --- | --- |
| First page of the outline, before any index exists | 250 ms (time cap) | 250 ms (time cap) |
| First 50 rows of the large list | 0.1 ms | 0.1 ms |
| Every top-level field name and type | 239 ms | not measured |
| Full index | 307 ms | 639 ms |
| Last 50 rows, using the index | 0.1 ms | 0.5 ms |
| Index memory | 26 KB | 24 KB |

Machine: Apple M4 Pro, 14 cores, 48 GB RAM, macOS 27.3, 2026-12-22.

The same test on Windows 11 ARM64, in a virtual machine on that Mac with 4 cores and 12 GB RAM:

| Step | JSON | XML |
| --- | --- | --- |
| First page of the outline | 251 ms (time cap) | 250 ms (time cap) |
| First 50 rows of the large list | 0.4 ms | 0.4 ms |
| Every top-level field name and type | 288 ms | not measured |
| Full index | 332 ms | 1,214 ms |
| Last 50 rows, using the index | 0.4 ms | 0.8 ms |

The first page has a time cap. When a large list has not been read to its end in time, the page is returned with what was found and is marked partial, so the reader sees the top of the document while indexing continues.
