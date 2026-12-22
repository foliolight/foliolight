// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Time the first page, indexing and a deep page on generated large files.
//! Usage: cargo run --release --example measure -- <folder> [megabytes]

use foliolight_core::Limits;
use foliolight_core::parsers::node::{Flow, OffsetIndex, Page, Request};
use foliolight_core::parsers::root_scan::{Budget, root_fields};
use foliolight_core::parsers::{json_index, xml};
use std::error::Error;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::time::{Duration, Instant};

const FIRST_PAGE: Duration = Duration::from_millis(250);
const TEXT: &str = "Synthetic record text for timing. It describes nothing real.";

fn generate(path: &Path, bytes: u64, json: bool) -> std::io::Result<()> {
    let mut out = BufWriter::new(File::create(path)?);
    let head = if json {
        "{\"title\":\"t\",\"rows\":["
    } else {
        "<report><title>t</title><rows>"
    };
    out.write_all(head.as_bytes())?;
    let mut written = 0u64;
    let mut i = 0u64;
    while written < bytes {
        let row = if json {
            let comma = if i == 0 { "" } else { "," };
            format!(
                "{comma}\n{{\"id\":\"R-{i}\",\"open\":true,\"score\":{},\"tags\":[\"a\",\"b\"],\"text\":\"{TEXT}\"}}",
                i % 6
            )
        } else {
            format!(
                "\n<row id=\"R-{i}\" open=\"true\"><score>{}</score><tag>a</tag><text>{TEXT}</text></row>",
                i % 6
            )
        };
        out.write_all(row.as_bytes())?;
        written += row.len() as u64;
        i += 1;
    }
    let tail = if json {
        "],\"last\":1}"
    } else {
        "</rows><last>1</last></report>"
    };
    out.write_all(tail.as_bytes())?;
    out.flush()
}

fn timed<T>(label: &str, run: impl FnOnce() -> T) -> T {
    let started = Instant::now();
    let value = run();
    println!(
        "  {label:<34}{:>9.1} ms",
        started.elapsed().as_secs_f64() * 1000.0
    );
    value
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let folder = args.next().ok_or("give a folder for the generated files")?;
    let megabytes: u64 = args.next().map_or(Ok(200), |a| a.parse())?;
    let limits = Limits::default();
    for json in [true, false] {
        let name = if json { "large.json" } else { "large.xml" };
        let path = Path::new(&folder).join(name);
        generate(&path, megabytes * 1024 * 1024, json)?;
        let size = std::fs::metadata(&path)?.len();
        println!("{name}: {:.1} MB", size as f64 / 1048576.0);

        let pages = |index: Option<&OffsetIndex>, request: Request| {
            let mut file = File::open(&path)?;
            let page = if json {
                json_index::children(&mut file, index, request, &limits)
            } else {
                xml::children(&mut file, index, request, &limits)
            };
            page.map_err(Box::<dyn Error>::from)
        };
        let mut request = Request {
            container: 0,
            line: 1,
            first: 0,
            count: 50,
            budget: FIRST_PAGE,
        };
        let top: Page = timed("first page of the outline", || pages(None, request))?;
        let rows = top
            .items
            .iter()
            .find(|c| c.name.as_deref() == Some("rows"))
            .ok_or("no rows")?;
        (request.container, request.line) = (rows.start, rows.line);
        let page = timed("first 50 rows", || pages(None, request))?;
        assert_eq!(page.items.len(), 50);
        if json {
            let found = timed("all top-level fields", || {
                root_fields(File::open(&path)?, &limits, &Budget::default())
                    .map_err(Box::<dyn Error>::from)
            })?;
            assert!(!found.partial && found.fields.len() == 3);
        }
        let index = timed("full index", || {
            let file = File::open(&path)?;
            let go = &mut |_| Flow::Continue;
            let index = if json {
                json_index::build(file, &limits, go).map(|built| built.map(|b| b.0))
            } else {
                xml::build(file, &limits, go)
            };
            index.map_err(Box::<dyn Error>::from)
        })?
        .ok_or("stopped")?;
        let total = index.child_count(request.container).ok_or("not indexed")?;
        request.first = total - 50;
        request.budget = Duration::from_secs(30);
        let last = timed("last 50 rows, with the index", || {
            pages(Some(&index), request)
        })?;
        assert_eq!(last.items.len(), 50);
        println!(
            "  {total} rows, index {:.1} KB",
            index.bytes() as f64 / 1024.0
        );
        std::fs::remove_file(&path)?;
    }
    Ok(())
}
