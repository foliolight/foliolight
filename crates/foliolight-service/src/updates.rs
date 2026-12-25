// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Asks whether there is a newer version. This is the only thing in
//! Foliolight that uses a network, and only when the setting is on. It reads
//! one small file and downloads nothing else.

use foliolight_core::config::{Config, write_whole};
use foliolight_core::paths::read_small;
use semver::Version;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::Read as _;
use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Always the file of the newest release that is not a pre-release.
pub const LATEST: &str =
    "https://github.com/foliolight/foliolight/releases/latest/download/latest.json";
/// Where people get it. Fixed here, never taken from the answer.
pub const PAGE: &str = "https://github.com/foliolight/foliolight/releases/latest";

const FORMAT: &str = "foliolight/release-manifest/v1";
const KEPT: &str = "updates.json";
const MAX_ANSWER: u64 = 64 * 1024;
const HOUR: u64 = 60 * 60;

/// What the last checks found, kept between starts.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Kept {
    /// When it was last asked, in seconds since 1970, whatever came of it.
    tried_at: u64,
    /// When there was last an answer.
    checked_at: Option<u64>,
    /// The newest version, as of then.
    version: Option<String>,
    /// Why the last try had no answer.
    problem: Option<String>,
}

#[derive(Deserialize)]
struct Manifest {
    schema: String,
    version: String,
}

fn read_kept(data: Option<&Path>) -> Kept {
    data.and_then(|d| read_small(&d.join(KEPT), MAX_ANSWER).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Whether to ask again. A clock that was set back does not stop it for good.
fn is_due(kept: &Kept, now: u64, hours: u32) -> bool {
    kept.tried_at > now || now - kept.tried_at >= u64::from(hours) * HOUR
}

fn is_newer(found: &str, own: &str) -> bool {
    match (Version::parse(found), Version::parse(own)) {
        (Ok(found), Ok(own)) => found > own,
        _ => false,
    }
}

fn read_answer(bytes: &[u8]) -> Result<String, &'static str> {
    let manifest: Manifest = serde_json::from_slice(bytes).map_err(|_| "update-unreadable")?;
    // Three numbers and nothing more, because the rest of a version can be any
    // text, and this is shown.
    match Version::parse(&manifest.version) {
        Ok(v) if manifest.schema == FORMAT && v.pre.is_empty() && v.build.is_empty() => {
            Ok(v.to_string())
        }
        _ => Err("update-unreadable"),
    }
}

/// Ask on a thread of its own, and leave it behind when the time is up:
/// looking up a name can take the system far longer.
fn ask(config: &Config, address: &str) -> Result<String, &'static str> {
    let limit = Duration::from_secs(config.updates.timeout_seconds.into());
    let (proxy, address) = (config.network.proxy.clone(), address.to_owned());
    let (answer, answered) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = answer.send(fetch(&proxy, &address, limit));
    });
    answered
        .recv_timeout(limit)
        .unwrap_or(Err("update-unreachable"))
}

/// Whether the proxy is one that is used. Others would be passed by in silence.
fn is_proxy(proxy: &str) -> bool {
    let scheme = proxy.split_once("://").map_or("http", |(scheme, _)| scheme);
    scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
}

fn fetch(proxy: &str, address: &str, limit: Duration) -> Result<String, &'static str> {
    let start = Instant::now();
    let mut client = reqwest::blocking::Client::builder()
        .user_agent(concat!("Foliolight/", env!("CARGO_PKG_VERSION")))
        .timeout(limit)
        // Also for every address it is sent on to.
        .https_only(address.starts_with("https:"));
    client = match proxy {
        "system" => client,
        "none" => client.no_proxy(),
        proxy if !is_proxy(proxy) => return Err("update-proxy"),
        proxy => client.proxy(reqwest::Proxy::all(proxy).map_err(|_| "update-proxy")?),
    };
    let client = client.build().map_err(|_| "update-unreachable")?;
    let mut answer = client
        .get(address)
        .send()
        .map_err(|_| "update-unreachable")?;
    if answer.status() == reqwest::StatusCode::NOT_FOUND {
        return Err("update-none");
    }
    if !answer.status().is_success() {
        return Err("update-refused");
    }
    let mut bytes = Vec::new();
    let mut part = [0; 4096];
    loop {
        // The limit of the client is for each part, not for all of them.
        if start.elapsed() > limit {
            return Err("update-unreachable");
        }
        match answer.read(&mut part).map_err(|_| "update-unreachable")? {
            0 => break,
            read => bytes.extend_from_slice(&part[..read]),
        }
        if bytes.len() as u64 > MAX_ANSWER {
            return Err("update-unreadable");
        }
    }
    read_answer(&bytes)
}

fn keep(data: Option<&Path>, kept: &Kept) {
    if let (Some(data), Ok(text)) = (data, serde_json::to_vec(kept)) {
        let _ = std::fs::create_dir_all(data);
        let _ = write_whole(&data.join(KEPT), &text);
    }
}

fn describe(kept: &Kept, own: &str) -> Value {
    let newer = kept.version.as_deref().filter(|v| is_newer(v, own));
    let state = match (newer, &kept.problem) {
        // A newer version stays known when a later check fails.
        (Some(_), _) => "available",
        (None, Some(_)) => "failed",
        (None, None) if kept.checked_at.is_some() => "current",
        (None, None) => "waiting",
    };
    json!({
        "state": state,
        "version": newer,
        "checkedAt": kept.checked_at,
        "problem": kept.problem,
        "page": PAGE,
    })
}

/// What is known about a newer version. Asks the network only when the
/// setting is on, and then once in the set number of hours, or `now`.
/// `last` is what this run knows, for when nothing can be kept in `data`.
pub fn check(
    config: &Config,
    data: Option<&Path>,
    last: &mut Kept,
    address: &str,
    now: bool,
) -> Value {
    if !config.updates.check {
        return json!({"state": "off", "page": PAGE});
    }
    let own = env!("CARGO_PKG_VERSION");
    let mut kept = read_kept(data);
    if last.tried_at > kept.tried_at {
        kept = last.clone();
    }
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    if now || is_due(&kept, time, config.updates.interval_hours) {
        kept.tried_at = time;
        // Before asking, so that another window does not ask as well.
        keep(data, &kept);
        match ask(config, address) {
            Ok(version) => {
                kept.checked_at = Some(time);
                kept.version = Some(version);
                kept.problem = None;
            }
            Err(problem) => kept.problem = Some(problem.to_owned()),
        }
        keep(data, &kept);
    }
    let known = describe(&kept, own);
    *last = kept;
    known
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

    /// Answers every request the same way, and counts them.
    fn server(status: &'static str, body: String) -> (String, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/latest.json", listener.local_addr().unwrap());
        let count = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&count);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                counted.fetch_add(1, Relaxed);
                let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
                while lines.next().is_some_and(|l| !l.unwrap().is_empty()) {}
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all((head + &body).as_bytes());
            }
        });
        (address, count)
    }

    fn manifest(version: &str) -> String {
        json!({"schema": FORMAT, "version": version, "artifacts": []}).to_string()
    }

    fn on() -> Config {
        let mut config = Config::default();
        config.updates.check = true;
        config.network.proxy = "none".into();
        config
    }

    #[test]
    fn nothing_is_asked_while_it_is_off() {
        let (address, count) = server("200 OK", manifest("99.0.0"));
        let answer = check(
            &Config::default(),
            None,
            &mut Kept::default(),
            &address,
            true,
        );
        assert_eq!(answer["state"], "off");
        assert_eq!(count.load(Relaxed), 0);
    }

    #[test]
    fn a_newer_version_is_found_and_asked_for_once_a_day() {
        let folder = tempfile::tempdir().unwrap();
        let (address, count) = server("200 OK", manifest("99.0.0"));
        for _ in 0..2 {
            let answer = check(
                &on(),
                Some(folder.path()),
                &mut Kept::default(),
                &address,
                false,
            );
            assert_eq!(
                (&answer["state"], &answer["version"]),
                (&json!("available"), &json!("99.0.0"))
            );
            assert_eq!(answer["page"], PAGE);
        }
        assert_eq!(count.load(Relaxed), 1);
        check(
            &on(),
            Some(folder.path()),
            &mut Kept::default(),
            &address,
            true,
        );
        assert_eq!(count.load(Relaxed), 2);
        // A failure later does not hide it.
        let (gone, _) = server("500 Oops", String::new());
        let answer = check(
            &on(),
            Some(folder.path()),
            &mut Kept::default(),
            &gone,
            true,
        );
        assert_eq!(
            (&answer["state"], &answer["problem"]),
            (&json!("available"), &json!("update-refused"))
        );
    }

    #[test]
    fn the_same_or_an_older_version_is_current() {
        for version in [env!("CARGO_PKG_VERSION"), "0.0.1"] {
            let (address, _) = server("200 OK", manifest(version));
            let answer = check(&on(), None, &mut Kept::default(), &address, false);
            assert_eq!(
                (&answer["state"], &answer["version"]),
                (&json!("current"), &Value::Null)
            );
        }
    }

    #[test]
    fn what_cannot_be_used_says_why() {
        let other = json!({"schema": "x/v1", "version": "99.0.0"}).to_string();
        let long = manifest("99.0.0") + &" ".repeat(MAX_ANSWER as usize);
        for (status, body, problem) in [
            ("404 Not Found", String::new(), "update-none"),
            ("503 Busy", String::new(), "update-refused"),
            (
                "200 OK",
                "<html>Sign in</html>".to_owned(),
                "update-unreadable",
            ),
            ("200 OK", manifest("newest"), "update-unreadable"),
            (
                "200 OK",
                manifest("99.0.0-get.it.elsewhere"),
                "update-unreadable",
            ),
            ("200 OK", manifest("99.0.0+1"), "update-unreadable"),
            ("200 OK", other, "update-unreadable"),
            ("200 OK", long, "update-unreadable"),
        ] {
            let (address, _) = server(status, body);
            let answer = check(&on(), None, &mut Kept::default(), &address, false);
            assert_eq!(
                (&answer["state"], &answer["problem"]),
                (&json!("failed"), &json!(problem))
            );
        }
        let closed = check(
            &on(),
            None,
            &mut Kept::default(),
            "http://127.0.0.1:1/latest.json",
            false,
        );
        assert_eq!(closed["problem"], "update-unreachable");
    }

    #[test]
    fn it_is_asked_once_when_nothing_can_be_kept() {
        let (address, count) = server("200 OK", manifest("99.0.0"));
        let mut last = Kept::default();
        for _ in 0..2 {
            let answer = check(&on(), None, &mut last, &address, false);
            assert_eq!(answer["state"], "available");
        }
        assert_eq!(count.load(Relaxed), 1);
    }

    #[test]
    fn a_proxy_that_cannot_be_used_is_not_passed_by() {
        let (address, count) = server("200 OK", manifest("99.0.0"));
        for proxy in ["htpp://proxy.example:8080", "socks5://proxy.example:1080"] {
            let mut config = on();
            config.network.proxy = proxy.into();
            let answer = check(&config, None, &mut Kept::default(), &address, false);
            assert_eq!(answer["problem"], "update-proxy", "{proxy}");
        }
        assert_eq!(count.load(Relaxed), 0);
        assert!(is_proxy("proxy.example:8080") && is_proxy("HTTP://proxy.example"));
    }

    #[test]
    fn an_answer_that_trickles_in_is_given_up() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/latest.json", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let mut stream = listener.accept().unwrap().0;
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\n");
            while stream.write_all(b" ").is_ok() {
                std::thread::sleep(Duration::from_millis(200));
            }
        });
        let mut config = on();
        config.updates.timeout_seconds = 1;
        let start = Instant::now();
        let answer = check(&config, None, &mut Kept::default(), &address, false);
        assert_eq!(answer["problem"], "update-unreachable");
        assert!(start.elapsed() < Duration::from_secs(4));
    }

    #[test]
    fn a_clock_set_back_does_not_stop_it() {
        let kept = Kept {
            tried_at: 1000 * HOUR,
            ..Kept::default()
        };
        assert!(is_due(&kept, 10, 24));
        assert!(!is_due(&kept, 1023 * HOUR, 24));
        assert!(is_due(&kept, 1024 * HOUR, 24));
    }
}
