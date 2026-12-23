// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Time what the window asks for against the budgets in the test strategy.
//! Everything goes through the service, so only drawing is left out.
//! Usage: cargo run --release -p foliolight-service --example budgets
//! Needs 2 GB in the temporary folder. Exits with 1 when a budget is missed.

#![allow(clippy::unwrap_used)]

use foliolight_service::{Folders, Host, Service};
use serde_json::{Value, json};
use std::fs::{File, create_dir_all};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Given {
    library: PathBuf,
    save: Mutex<Option<PathBuf>>,
}

impl Host for Given {
    fn choose_folder(&self) -> Option<PathBuf> {
        Some(self.library.clone())
    }
    fn choose_file(&self) -> Option<PathBuf> {
        None
    }
    fn choose_save(&self, _: &str, _: Option<&Path>) -> Option<PathBuf> {
        self.save.lock().unwrap().clone()
    }
    fn open(&self, _: &Path) -> io::Result<()> {
        Ok(())
    }
    fn reveal(&self, _: &Path) -> io::Result<()> {
        Ok(())
    }
    fn downloads(&self) -> Option<PathBuf> {
        None
    }
}

struct App {
    service: Service,
    library: Value,
    missed: usize,
}

impl App {
    fn ask(&self, command: &str, args: &Value) -> Value {
        loop {
            let answer = self.service.call(command, args.clone());
            let answer = answer.unwrap_or_else(|e| panic!("{command}: {e:?}"));
            if answer["waiting"] != true && answer["done"] != false {
                return answer;
            }
        }
    }

    fn open(&self, path: &str) -> Value {
        let args = json!({"library": self.library, "path": path});
        let session = self.ask("open", &args)["session"].clone();
        // The window shows the first page as soon as there is one.
        while self.ask("status", &json!({ "session": session }))["phase"] == "opening" {
            std::thread::sleep(Duration::from_millis(2));
        }
        session
    }

    /// Wait until a file was read to its end and hashed.
    fn finish(&self, session: &Value) {
        loop {
            let status = self.ask("status", &json!({ "session": session }));
            if status["finished"] == true && status["sha256"].is_string() {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn outline(&self, session: &Value) {
        let root = self.ask("root", &json!({ "session": session }));
        let args = json!({"session": session, "id": root["id"], "line": root["line"], "first": 0, "count": 100});
        self.ask("children", &args);
    }

    fn within<T>(&mut self, budget: u64, what: &str, run: impl FnOnce(&Self) -> T) -> T {
        let started = Instant::now();
        let value = run(self);
        let took = started.elapsed().as_secs_f64() * 1000.0;
        let good = took <= budget as f64;
        self.missed += usize::from(!good);
        let mark = if good { "" } else { "  MISSED" };
        println!("| {what} | {budget} ms | {took:.0} ms{mark} |");
        value
    }
}

fn memory() -> String {
    let id = std::process::id().to_string();
    let found = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &id])
        .output();
    let kilobytes = found
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok()?.trim().parse::<u64>().ok());
    kilobytes.map_or("not measured".into(), |k| format!("{} MB", k / 1024))
}

fn write(path: &Path, content: &[u8]) {
    create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

/// Repeat one line until the file is this large.
fn large(path: &Path, megabytes: u64, head: &str, row: &dyn Fn(u64) -> String, tail: &str) {
    create_dir_all(path.parent().unwrap()).unwrap();
    let mut out = BufWriter::new(File::create(path).unwrap());
    out.write_all(head.as_bytes()).unwrap();
    let (mut written, mut i) = (0, 0);
    while written < megabytes * 1024 * 1024 {
        let row = row(i);
        out.write_all(row.as_bytes()).unwrap();
        written += row.len() as u64;
        i += 1;
    }
    out.write_all(tail.as_bytes()).unwrap();
    out.flush().unwrap();
}

/// Memory of a new process that shows one file.
fn memory_with(folder: &Path, path: &str) -> String {
    let own = std::env::current_exe().unwrap();
    let mut command = std::process::Command::new(own);
    let out = command.arg(folder).arg(path).output().unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn show_one(folder: &Path, path: &str) {
    let host = Given {
        library: folder.join("library"),
        ..Given::default()
    };
    let service = Service::new(Arc::new(host), Folders::default());
    let library = service.call("chooseLibrary", json!({})).unwrap()["library"].clone();
    let app = App {
        service,
        library,
        missed: 0,
    };
    let session = app.open(path);
    app.finish(&session);
    app.outline(&session);
    let views = app.ask("views", &json!({ "session": session }));
    if let Some(view) = views["matching"][0].as_str() {
        let view = app.ask("view", &json!({"session": session, "view": view}));
        for data in view["datasets"].as_array().unwrap() {
            let args = json!({"session": session, "view": view["about"]["id"], "dataset": data["id"], "count": 100});
            app.ask("rows", &args);
        }
    }
    println!("{}", memory());
}

fn main() {
    let mut args = std::env::args().skip(1);
    if let (Some(folder), Some(path)) = (args.next(), args.next()) {
        return show_one(Path::new(&folder), &path);
    }
    let folder = tempfile::tempdir().unwrap();
    let library = folder.path().join("library");
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    for i in 0..10_000 {
        let (system, month, n) = (i % 20, i % 12 + 1, i / 20);
        let name = format!(
            "Example {system:02}/SSP/{}/ssp-2025-{month:02}-{n}.json",
            n % 10
        );
        write(&library.join(name), b"{}");
    }
    let ssp = fixtures.join("library/Aster Example Cloud/SSP/ssp-2026-10.json");
    let ssp: Value = serde_json::from_slice(&std::fs::read(ssp).unwrap()).unwrap();
    for i in 0..50 {
        let mut one = ssp.clone();
        one["system-security-plan"]["metadata"]["last-modified"] = json!(format!(
            "2026-{:02}-{:02}T00:00:00Z",
            i % 12 + 1,
            i % 28 + 1
        ));
        let name = format!("Versions/SSP/ssp {i}.json");
        write(&library.join(name), one.to_string().as_bytes());
    }
    let mut big = ssp;
    let place = "/system-security-plan/control-implementation/implemented-requirements";
    let list = big.pointer_mut(place).unwrap().as_array_mut().unwrap();
    let some = list.clone();
    let times = 10 * 1024 * 1024 / json!(some).to_string().len() + 1;
    *list = some
        .iter()
        .cycle()
        .take(some.len() * times)
        .cloned()
        .collect();
    write(
        &library.join("Large/SSP/ssp.json"),
        big.to_string().as_bytes(),
    );

    let report = fixtures.join("formats/vulnerability-detail-report/valid.json");
    let mut report: Value = serde_json::from_slice(&std::fs::read(report).unwrap()).unwrap();
    let list = report["vulnerabilities"].as_array().unwrap().clone();
    let many = (0..200_000).map(|i| {
        let mut one = list[i % list.len()].clone();
        one["providerTrackingId"] = json!(format!("EX-{i}"));
        one
    });
    report["vulnerabilities"] = many.collect();
    write(
        &library.join("Large/VDR/report.json"),
        report.to_string().as_bytes(),
    );
    drop(report);

    let text = "Synthetic record text for timing. It describes nothing real.";
    large(
        &library.join("Large/Other/rows.json"),
        100,
        "{\"title\":\"t\",\"rows\":[{}",
        &|i| {
            format!(
                ",\n{{\"id\":\"R-{i}\",\"score\":{},\"text\":\"{text}\"}}",
                i % 6
            )
        },
        "]}",
    );
    large(
        &library.join("Large/Other/rows.xml"),
        300,
        "<report><title>t</title><rows>",
        &|i| {
            format!(
                "\n<row id=\"R-{i}\"><score>{}</score><text>{text}</text></row>",
                i % 6
            )
        },
        "</rows></report>",
    );

    let host = Arc::new(Given {
        library,
        ..Given::default()
    });
    let folders = Folders {
        data: Some(folder.path().join("data")),
        ..Folders::default()
    };
    let service = Service::new(host.clone(), folders);
    let library = service.call("chooseLibrary", json!({})).unwrap()["library"].clone();
    let mut app = App {
        service,
        library,
        missed: 0,
    };
    println!("| Measure | Budget | Result |\n| --- | --- | --- |");
    let library = app.library.clone();
    let list = |path: &str| json!({"library": library, "path": path});
    app.within(500, "First level of a library of 10,000 files", |a| {
        a.ask("list", &list(""))
    });
    let versions = list("Versions/SSP");
    app.within(300, "Order 50 versions by the dates in them", |a| {
        a.ask("list", &versions)
    });
    app.within(2000, "Every folder of it", |a| {
        let mut left = vec![String::new()];
        let mut files = 0;
        while let Some(path) = left.pop() {
            let found = a.ask("list", &list(&path));
            for entry in found["entries"].as_array().unwrap() {
                if entry["kind"] == "folder" || entry["kind"] == "system" {
                    left.push(entry["path"].as_str().unwrap().to_owned());
                } else {
                    files += 1;
                }
            }
        }
        assert!(files > 10_000, "{files}");
    });
    let view_of = |a: &App, session: &Value| {
        let views = a.ask("views", &json!({ "session": session }));
        let view = views["matching"][0].clone();
        a.ask("view", &json!({"session": session, "view": view}))
    };
    let table_of = |view: &Value| {
        let pages = view["layout"]["pages"].as_array().unwrap().iter();
        let mut all = pages.flat_map(|p| p["sections"].as_array().unwrap());
        all.find(|s| s["layout"] == "table").unwrap().clone()
    };
    app.within(
        1000,
        "10 MB OSCAL SSP to its first page as a document",
        |a| {
            let session = a.open("Large/SSP/ssp.json");
            view_of(a, &session)
        },
    );
    app.within(3000, "100 MB JSON to the first page of the outline", |a| {
        let session = a.open("Large/Other/rows.json");
        a.outline(&session);
    });
    let xml = app.within(5000, "300 MB XML to the first page of the outline", |a| {
        let session = a.open("Large/Other/rows.xml");
        a.outline(&session);
        session
    });
    app.finish(&xml);

    let started = Instant::now();
    let session = app.open("Large/VDR/report.json");
    app.finish(&session);
    println!(
        "| Read and hash a report of 200,000 records | | {} ms |",
        started.elapsed().as_millis()
    );
    let view = view_of(&app, &session);
    let id = view["about"]["id"].clone();
    app.within(200, "Fit check of the same report", |a| {
        a.ask("view", &json!({"session": session, "view": id}))
    });
    let table = table_of(&view);
    let rows = |filters: Value, search: &str| {
        json!({"session": session, "view": id, "dataset": table["dataset"],
            "filters": filters, "search": search, "count": 100})
    };
    let started = Instant::now();
    app.ask("rows", &rows(json!([]), ""));
    println!(
        "| Read its 200,000 records into a table | | {} ms |",
        started.elapsed().as_millis()
    );
    let pages = view["layout"]["pages"].as_array().unwrap().iter();
    let mut sections = pages.flat_map(|p| p["sections"].as_array().unwrap());
    let charts = sections.find(|s| s["layout"] == "dashboard").unwrap();
    let ask = |filters: Value| json!({"session": session, "view": id, "section": charts["id"], "filters": filters});
    let first = app.ask("dashboard", &ask(json!([])));
    let filter = first["widgets"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|w| Some(w["groups"].as_array()?.first()?["filter"].clone()))
        .unwrap();
    app.within(
        100,
        "Every chart again after a filter, 200,000 records",
        |a| a.ask("dashboard", &ask(json!([filter]))),
    );
    app.within(200, "Go back to this file", |a| {
        a.ask("status", &json!({ "session": session }));
        a.ask("rows", &rows(json!([]), ""))
    });
    for (format, budget) in [("csv", 5000), ("xlsx", 5000)] {
        *host.save.lock().unwrap() = Some(folder.path().join(format!("out.{format}")));
        app.within(budget, &format!("Export 200,000 rows as {format}"), |a| {
            let args = json!({"session": session, "view": id, "name": "All", "format": format,
                "section": table["id"], "question": {"view": id, "dataset": table["dataset"]}});
            let job = a.ask("export", &args)["job"].clone();
            loop {
                let state = a
                    .service
                    .call("exportStatus", json!({ "job": job }))
                    .unwrap();
                if state["done"] == true {
                    return assert!(state["problem"].is_null(), "{state}");
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        });
    }
    println!("\nMemory of a process that shows one file, without its window:");
    for (what, path) in [
        ("300 MB XML", "Large/Other/rows.xml"),
        ("100 MB JSON", "Large/Other/rows.json"),
        (
            "Report of 200,000 records, as a table",
            "Large/VDR/report.json",
        ),
        ("A small file", "Example 00/SSP/0/ssp-2025-01-0.json"),
    ] {
        println!("- {what}: {}", memory_with(folder.path(), path));
    }
    if app.missed > 0 {
        println!("{} budgets were missed.", app.missed);
        std::process::exit(1);
    }
}
