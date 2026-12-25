// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! The records of an open file, read on their own thread and then kept.

use crate::failure::{Answer, Failure};
use foliolight_core::condition::Condition;
use foliolight_core::dataset::{Definition, QueryError, Table};
use foliolight_core::dates::Millis;
use foliolight_core::document::Shared;
use foliolight_core::parsers::node::Flow;
use serde_json::Value;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const FIRST_WAIT: Duration = Duration::from_millis(400);

/// The question last asked of a table, and its rows in order.
type Asked = Option<(String, Arc<Vec<u32>>)>;

pub struct Records {
    done: Mutex<Option<Answer<Arc<Table>>>>,
    ready: Condvar,
    read: AtomicU64,
    stop: AtomicBool,
    last: Mutex<Asked>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn now() -> Millis {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |d| d.as_millis() as Millis)
}

pub fn unknown(error: QueryError) -> Failure {
    let QueryError::UnknownField(name) = error;
    Failure::with("bad-request", format!("no field {name}"))
}

/// Several conditions that must all hold, as the window sends them.
pub fn conditions(given: &[Value]) -> Answer<Condition> {
    let each = given.iter().map(|value| {
        let parsed = Condition::parse(value, "");
        parsed.map_err(|m| Failure::with("bad-request", format!("{}: {}", m.at, m.message)))
    });
    Ok(Condition::All(each.collect::<Answer<_>>()?))
}

impl Records {
    pub fn start(document: Shared, definition: Definition) -> Answer<Arc<Self>> {
        let records = Arc::new(Self {
            done: Mutex::default(),
            ready: Condvar::new(),
            read: AtomicU64::new(0),
            stop: AtomicBool::new(false),
            last: Mutex::default(),
        });
        let worker = Arc::clone(&records);
        std::thread::Builder::new()
            .name("read-records".into())
            .spawn(move || {
                let built = Table::build(&document, &definition, now(), &mut |read| {
                    worker.read.store(read as u64, Relaxed);
                    if worker.stop.load(Relaxed) {
                        Flow::Stop
                    } else {
                        Flow::Continue
                    }
                });
                let answer = match built {
                    Ok(Some(table)) => Ok(Arc::new(table)),
                    Ok(None) => Err(Failure::new("cancelled")),
                    Err(error) => Err(error.into()),
                };
                *lock(&worker.done) = Some(answer);
                worker.ready.notify_all();
            })?;
        Ok(records)
    }

    /// The table, or how many records have been read if it is not ready soon.
    pub fn table(&self) -> Answer<Result<Arc<Table>, u64>> {
        let done = lock(&self.done);
        let waited = self
            .ready
            .wait_timeout_while(done, FIRST_WAIT, |d| d.is_none());
        let (done, _) = waited.unwrap_or_else(PoisonError::into_inner);
        match done.as_ref() {
            Some(Ok(table)) => Ok(Ok(Arc::clone(table))),
            Some(Err(failure)) => Err(failure.clone()),
            None => Ok(Err(self.read.load(Relaxed))),
        }
    }

    pub fn stop(&self) {
        self.stop.store(true, Relaxed);
    }

    /// Rows for a question. The last answer is kept, since the window asks
    /// for one page after another.
    pub fn rows(
        &self,
        question: String,
        find: impl FnOnce() -> Answer<Vec<u32>>,
    ) -> Answer<Arc<Vec<u32>>> {
        if let Some((last, rows)) = lock(&self.last).as_ref()
            && *last == question
        {
            return Ok(Arc::clone(rows));
        }
        let rows = Arc::new(find()?);
        *lock(&self.last) = Some((question, Arc::clone(&rows)));
        Ok(rows)
    }
}
