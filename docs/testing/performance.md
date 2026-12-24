# Performance Measurements

Budgets are in the [test strategy](test-strategy.md#6-performance-budgets). These are measured results, each labelled with the machine it ran on. None of them come from the reference machine in ASSUMPTION A-24 (4-core laptop, 8 GB RAM), so none of them prove a budget is met there.

Reproduce with:

```
cargo run --release --example measure -- <folder> 200
```

The second set, below, needs no folder. It makes its own files:

```
cargo run --release -p foliolight-service --example budgets
```

## Version 1: everything behind the window

These times are for the whole service: the same calls the window makes, from the call to its answer. They leave out drawing. The files are generated, on the local SSD, and were just written, so the file cache was warm. Another program was using one processor core during the run.

| Measure | Budget | Result |
| --- | --- | --- |
| First level of a library of 10,000 files | 500 ms | 1 ms |
| Order 50 versions by the dates in them | 300 ms | 2 ms |
| Every folder of the library | 2,000 ms | 276 ms |
| 10 MB OSCAL SSP to its first page as a document | 1,000 ms | 204 ms |
| 100 MB JSON to the first page of the outline | 3,000 ms | 240 ms |
| 300 MB XML to the first page of the outline | 5,000 ms | 1,082 ms |
| Read and hash a report of 200,000 records | none | 419 ms |
| Fit check of the same report | 200 ms | 37 ms |
| Read its 200,000 records into a table | none | 1,567 ms |
| Every chart again after a filter, 200,000 records | 100 ms | 3 ms |
| Go back to a file that is already open | 200 ms | under 1 ms |
| Export 200,000 rows as CSV | 5,000 ms | 206 ms |
| Export 200,000 rows as XLSX | 5,000 ms | 556 ms |

Memory of a new process that shows one file. The web view of the window is not in these numbers.

| File | Memory |
| --- | --- |
| A small file | 16 MB |
| 300 MB XML, in the outline | 17 MB |
| 100 MB JSON, in the outline | 16 MB |
| Report of 200,000 records, as a table | 450 MB |

Machine: Apple M4 Pro, 14 cores, 48 GB RAM, macOS 27.3, 2026-12-23. Not measured on Windows.

## Version 1: the program

Measured on the same Mac, which is not what Foliolight is for. The web view there is WebKit, not WebView2.

| Measure | Budget | Result |
| --- | --- | --- |
| Release zip | Under 15 MB | 11.4 MB |
| Memory of all processes at the start screen, no library | Under 200 MB | About 197 MB (102 MB Foliolight, 95 MB WebKit; shared memory is counted more than once) |
| Cold start to a usable window | 1.5 s | Not measured |
| First results for 1,000 files on a network share | 1 s | Not measured |
| Scrolling a table of 10,000 rows | 60 frames a second | Not measured |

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
