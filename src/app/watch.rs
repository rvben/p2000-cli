use super::error::{Error, Kind};
use super::feed::{Alert, Reader};
use super::{Source, clean};
use chrono::{DateTime, FixedOffset};
use serde::Serialize;
use std::collections::{HashSet, VecDeque};
use std::io::{self, Write};
use std::num::NonZeroUsize;
use std::time::Duration;

#[derive(Hash, Eq, PartialEq)]
enum Identity {
    Guid(String),
    Link(String),
    Content(DateTime<FixedOffset>, String, Option<String>),
}

impl From<&Alert> for Identity {
    fn from(alert: &Alert) -> Self {
        if let Some(guid) = alert
            .guid
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Self::Guid(guid.to_owned())
        } else if let Some(link) = &alert.link {
            Self::Link(link.clone())
        } else {
            Self::Content(
                alert.published_at,
                alert.title.clone(),
                alert.description.clone(),
            )
        }
    }
}

#[derive(Serialize)]
struct Record<'a> {
    alert: &'a Alert,
    source: &'a Source,
}

fn emit(out: &mut impl Write, alert: &Alert, source: &Source, json: bool) -> io::Result<()> {
    if json {
        let mut line = serde_json::to_vec(&Record { alert, source })?;
        line.push(b'\n');
        out.write_all(&line)?;
    } else {
        writeln!(
            out,
            "{}  {}",
            alert.published_at.format("%Y-%m-%d %H:%M:%S %:z"),
            clean(&alert.title)
        )?;
    }
    out.flush()
}

pub(super) fn follow(
    reader: &mut Reader,
    baseline: Vec<Alert>,
    source: &Source,
    count: Option<NonZeroUsize>,
    interval: Duration,
    json: bool,
    out: &mut impl Write,
) -> Result<u8, Error> {
    let mut history: VecDeque<HashSet<Identity>> = VecDeque::new();
    if !baseline.is_empty() {
        history.push_back(baseline.iter().map(Identity::from).collect());
    }
    if !json {
        writeln!(
            io::stderr().lock(),
            "Watching {} every {}s for new alerts. Ctrl+C to stop.\n{} | CC BY-NC-ND 3.0 {}",
            source.feed_url,
            interval.as_secs(),
            source.provider,
            source.license_url
        )
        .map_err(|e| Kind::Io.error(e))?;
    }

    let mut emitted = 0usize;
    loop {
        std::thread::sleep(interval);
        let Some(mut alerts) = reader.read()? else {
            continue;
        };
        if alerts.is_empty() {
            continue;
        }
        alerts.sort_by_key(|alert| alert.published_at);
        let mut current = HashSet::new();
        let mut fresh = Vec::new();
        for alert in &alerts {
            let key = Identity::from(alert);
            let seen = history.iter().any(|keys| keys.contains(&key));
            if current.insert(key) && !seen {
                fresh.push(alert);
            }
        }
        if history
            .back()
            .is_some_and(|previous| previous.is_disjoint(&current))
        {
            let message =
                "Feed snapshots have no alerts in common. Some alerts may have been missed.";
            let mut err = io::stderr().lock();
            if json {
                writeln!(
                    err,
                    "{}",
                    serde_json::json!({"warning":{"kind":"possible_gap","message":message}})
                )
            } else {
                writeln!(err, "p2000: {message}")
            }
            .map_err(|e| Kind::Io.error(e))?;
        }
        for alert in fresh {
            if let Err(e) = emit(out, alert, source, json) {
                return if e.kind() == io::ErrorKind::BrokenPipe {
                    Ok(0)
                } else {
                    Err(Kind::Io.error(e))
                };
            }
            emitted += 1;
            if count.is_some_and(|limit| emitted == limit.get()) {
                return Ok(0);
            }
        }
        if history.back() != Some(&current) {
            if history.len() == 4 {
                history.pop_front();
            }
            history.push_back(current);
        }
    }
}
