// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Serves the interface and the service to a browser on this computer, so
//! tests drive the real interface against the real code. The app does not
//! depend on this program and never contains it.
//!
//! `foliolight-bridge --ui DIR --data DIR [--port N]`

use foliolight_service::{Folders, Host, Service};
use serde_json::{Value, json};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

const MAX_BODY: u64 = 4 * 1024 * 1024;
/// The same policy as the app, except for where requests go.
const POLICY: &str = "default-src 'self'; script-src 'self'; style-src 'self'; \
    img-src 'self' data: blob:; connect-src 'self'; object-src 'none'; frame-src 'none'; \
    base-uri 'none'; form-action 'none'";

/// Answers that dialogs give, set by the test, and what was opened.
#[derive(Default)]
struct Answers {
    folder: Option<PathBuf>,
    file: Option<PathBuf>,
    save: Option<PathBuf>,
    asked_to_save: Vec<String>,
    opened: Vec<PathBuf>,
}

#[derive(Default)]
struct TestHost(Mutex<Answers>);

impl TestHost {
    fn answers(&self) -> MutexGuard<'_, Answers> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set(&self, new: &Value) {
        let path = |name: &str| new[name].as_str().map(PathBuf::from);
        let mut answers = self.answers();
        answers.folder = path("folder").or(answers.folder.take());
        answers.file = path("file").or(answers.file.take());
        answers.save = path("save").or(answers.save.take());
    }

    fn report(&self) -> Value {
        let answers = self.answers();
        json!({"opened": answers.opened, "askedToSave": answers.asked_to_save})
    }
}

impl Host for TestHost {
    fn choose_folder(&self) -> Option<PathBuf> {
        self.answers().folder.clone()
    }
    fn choose_file(&self) -> Option<PathBuf> {
        self.answers().file.clone()
    }
    fn choose_save(&self, name: &str, _folder: Option<&Path>) -> Option<PathBuf> {
        let mut answers = self.answers();
        answers.asked_to_save.push(name.to_owned());
        answers.save.clone()
    }
    fn open(&self, path: &Path) -> io::Result<()> {
        self.answers().opened.push(path.to_owned());
        Ok(())
    }
    fn reveal(&self, path: &Path) -> io::Result<()> {
        self.open(path)
    }
    fn open_page(&self, address: &str) -> io::Result<()> {
        self.open(Path::new(address))
    }
    fn downloads(&self) -> Option<PathBuf> {
        None
    }
}

struct Server {
    host: Arc<TestHost>,
    service: Service,
    ui: PathBuf,
    /// The only `Host` header accepted, so another site cannot reach this.
    name: String,
}

fn main() -> io::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let value = |flag: &str| {
        let at = args.iter().position(|a| a == flag)?;
        args.get(at + 1).cloned()
    };
    let port = value("--port").and_then(|p| p.parse().ok()).unwrap_or(0);
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
    let name = format!("127.0.0.1:{}", listener.local_addr()?.port());
    let data = value("--data").map(PathBuf::from);
    let host = Arc::new(TestHost::default());
    let folders = Folders {
        policy: data.iter().cloned().collect(),
        data,
        ..Folders::default()
    };
    let server = Arc::new(Server {
        service: Service::new(host.clone(), folders)
            .with_updates_at(format!("http://{name}/latest.json")),
        host,
        ui: PathBuf::from(value("--ui").unwrap_or_else(|| "app/dist-bridge".into()))
            .canonicalize()?,
        name,
    });
    println!("http://{}/", server.name);
    for stream in listener.incoming() {
        let server = Arc::clone(&server);
        std::thread::spawn(move || {
            if let Ok(stream) = stream {
                let _ = server.answer(stream);
            }
        });
    }
    Ok(())
}

impl Server {
    fn answer(&self, stream: TcpStream) -> io::Result<()> {
        let mut reader = BufReader::new(stream.try_clone()?);
        let mut first = String::new();
        reader.by_ref().take(8192).read_line(&mut first)?;
        let mut words = first.split_whitespace();
        let (method, target) = (words.next().unwrap_or(""), words.next().unwrap_or("/"));
        let (mut length, mut is_json, mut same_host) = (0, false, false);
        loop {
            let mut line = String::new();
            reader.by_ref().take(16384).read_line(&mut line)?;
            let line = line.trim_end();
            if line.is_empty() {
                break;
            }
            let (key, value) = line.split_once(':').unwrap_or((line, ""));
            match key.to_ascii_lowercase().as_str() {
                "content-length" => length = value.trim().parse().unwrap_or(0),
                "content-type" => is_json = value.trim().starts_with("application/json"),
                "host" => same_host = value.trim() == self.name,
                _ => {}
            }
        }
        if !same_host {
            return send(stream, 403, "text/plain", b"");
        }
        if method == "GET" && target == "/latest.json" {
            let newest = json!({"schema": "foliolight/release-manifest/v1", "version": "99.0.0"});
            return send(
                stream,
                200,
                "application/json",
                newest.to_string().as_bytes(),
            );
        }
        if method == "GET" {
            return self.file(stream, target);
        }
        // Other sites cannot send this type without asking first.
        if method != "POST" || !is_json || length > MAX_BODY {
            return send(stream, 400, "text/plain", b"");
        }
        let mut body = Vec::new();
        reader.take(length).read_to_end(&mut body)?;
        let args = serde_json::from_slice(&body).unwrap_or(Value::Null);
        let (status, answer) = if target == "/host" {
            self.host.set(&args);
            (200, self.host.report())
        } else {
            let command = target.strip_prefix("/call/").unwrap_or("");
            match self.service.call(command, args) {
                Ok(value) => (200, value),
                Err(failure) => (422, json!(failure)),
            }
        };
        send(
            stream,
            status,
            "application/json",
            answer.to_string().as_bytes(),
        )
    }

    fn file(&self, stream: TcpStream, target: &str) -> io::Result<()> {
        let target = target
            .split('?')
            .next()
            .unwrap_or("/")
            .trim_start_matches('/');
        let path = self.ui.join(if target.is_empty() {
            "index.html"
        } else {
            target
        });
        let real = path.canonicalize().ok().filter(|p| p.starts_with(&self.ui));
        let Some(bytes) = real.and_then(|p| std::fs::read(p).ok()) else {
            return send(stream, 404, "text/plain", b"");
        };
        let kind = match path.extension().and_then(|e| e.to_str()) {
            Some("html") | None => "text/html; charset=utf-8",
            Some("js") => "text/javascript",
            Some("css") => "text/css",
            Some("svg") => "image/svg+xml",
            _ => "application/octet-stream",
        };
        send(stream, 200, kind, &bytes)
    }
}

fn send(mut stream: TcpStream, status: u16, kind: &str, body: &[u8]) -> io::Result<()> {
    let head = format!(
        "HTTP/1.1 {status} -\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\
         Content-Security-Policy: {POLICY}\r\nX-Content-Type-Options: nosniff\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}
