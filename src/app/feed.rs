use super::error::{Error, Kind};
use chrono::{DateTime, FixedOffset};
use chrono_tz::Europe::Amsterdam;
use roxmltree::{Document, Node, ParsingOptions};
use serde::Serialize;
use std::time::Duration;
use ureq::http::header::{ETAG, HeaderValue, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED};

pub const BASE: &str = "https://alarmeringen.nl/feeds/";
pub const LICENSE: &str = "https://creativecommons.org/licenses/by-nc-nd/3.0/";
const MAX_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Serialize)]
pub struct Alert {
    pub published_at: DateTime<FixedOffset>,
    pub title: String,
    pub description: Option<String>,
    pub link: Option<String>,
    pub guid: Option<String>,
}

fn transport_error(error: ureq::Error) -> Error {
    let kind = match &error {
        ureq::Error::Timeout(_) => Kind::Timeout,
        ureq::Error::Io(e) if e.kind() == std::io::ErrorKind::TimedOut => Kind::Timeout,
        ureq::Error::BodyExceedsLimit(_) => Kind::Feed,
        _ => Kind::Network,
    };
    kind.error(error)
}

pub struct Reader {
    url: String,
    client: ureq::Agent,
    etag: Option<HeaderValue>,
    modified: Option<HeaderValue>,
}

impl Reader {
    pub fn new(url: String, timeout: Duration) -> Self {
        let client = ureq::Agent::config_builder()
            .timeout_global(Some(timeout))
            .max_redirects(0)
            .http_status_as_error(false)
            .user_agent(concat!("p2000/", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        Self {
            url,
            client,
            etag: None,
            modified: None,
        }
    }

    /// None means the server validated a previously read snapshot.
    pub fn read(&mut self) -> Result<Option<Vec<Alert>>, Error> {
        let mut request = self
            .client
            .get(&self.url)
            .header("Accept", "application/rss+xml, application/xml, text/xml");
        if let Some(value) = &self.etag {
            request = request.header(IF_NONE_MATCH, value);
        }
        if let Some(value) = &self.modified {
            request = request.header(IF_MODIFIED_SINCE, value);
        }
        let mut response = request.call().map_err(transport_error)?;
        let status = response.status().as_u16();
        let etag = response.headers().get(ETAG).cloned();
        let modified = response.headers().get(LAST_MODIFIED).cloned();
        if status == 304 && (self.etag.is_some() || self.modified.is_some()) {
            if etag.is_some() {
                self.etag = etag;
            }
            if modified.is_some() {
                self.modified = modified;
            }
            return Ok(None);
        }
        if status != 200 {
            let kind = if matches!(status, 408 | 429 | 500..=599) {
                Kind::UpstreamUnavailable
            } else {
                Kind::Http
            };
            return Err(kind.error(format!("The feed returned HTTP {status}.")));
        }
        let bytes = response
            .body_mut()
            .with_config()
            .limit(MAX_BYTES)
            .read_to_vec()
            .map_err(transport_error)?;
        let xml = std::str::from_utf8(&bytes)
            .map_err(|_| Kind::Feed.error("The RSS feed is not UTF-8."))?;
        let alerts = parse(xml)?;
        self.etag = etag;
        self.modified = modified;
        Ok(Some(alerts))
    }
}

fn children<'a, 'input>(
    parent: Node<'a, 'input>,
    tag: &'a str,
) -> impl Iterator<Item = Node<'a, 'input>> {
    parent.children().filter(move |n| {
        n.is_element() && n.tag_name().namespace().is_none() && n.tag_name().name() == tag
    })
}

fn field(parent: Node<'_, '_>, tag: &str) -> Result<Option<String>, Error> {
    let mut matches = children(parent, tag);
    let Some(node) = matches.next() else {
        return Ok(None);
    };
    if matches.next().is_some() || node.children().any(|n| n.is_element()) {
        return Err(Kind::Feed.error(format!("Ambiguous RSS field {tag}.")));
    }
    let value: String = node
        .children()
        .filter(|n| n.is_text())
        .filter_map(|n| n.text())
        .collect();
    Ok(Some(value))
}

fn required(parent: Node<'_, '_>, tag: &str) -> Result<String, Error> {
    field(parent, tag)?
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| Kind::Feed.error(format!("Missing or empty RSS field {tag}.")))
}

fn trim_xml_space(value: &str) -> &str {
    value.trim_matches([' ', '\t', '\r', '\n'])
}

fn parse(xml: &str) -> Result<Vec<Alert>, Error> {
    let doc = Document::parse_with_options(
        xml,
        ParsingOptions {
            nodes_limit: 150_000,
            ..Default::default()
        },
    )
    .map_err(|e| Kind::Feed.error(format!("Invalid RSS XML: {e}")))?;
    let root = doc.root_element();
    if root.tag_name().namespace().is_some()
        || !root.has_tag_name("rss")
        || root.attribute("version") != Some("2.0")
    {
        return Err(Kind::Feed.error("Expected an RSS 2.0 document."));
    }
    let mut channels = children(root, "channel");
    let channel = channels
        .next()
        .ok_or_else(|| Kind::Feed.error("Missing RSS channel."))?;
    if channels.next().is_some() {
        return Err(Kind::Feed.error("Multiple RSS channels."));
    }
    for tag in ["title", "link", "description"] {
        required(channel, tag)?;
    }
    let mut alerts = Vec::new();
    for item in children(channel, "item") {
        let title = required(item, "title")?;
        let date = required(item, "pubDate")?;
        if !date.is_ascii() {
            return Err(Kind::Feed.error("RSS pubDate must be an ASCII RFC 2822 date."));
        }
        let time = DateTime::parse_from_rfc2822(trim_xml_space(&date))
            .map_err(|e| Kind::Feed.error(format!("Invalid RSS pubDate: {e}")))?;
        let link = field(item, "link")?
            .as_deref()
            .map(trim_xml_space)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        if let Some(raw) = &link {
            let parsed = fluent_uri::Uri::parse(raw.as_str())
                .map_err(|_| Kind::Feed.error("Invalid RSS item link."))?;
            let scheme = parsed.scheme().as_str();
            let http = scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https");
            if !http || parsed.authority().is_none_or(|a| a.host().is_empty()) {
                return Err(Kind::Feed.error("Expected an absolute HTTP(S) RSS item link."));
            }
        }
        alerts.push(Alert {
            title,
            published_at: time.with_timezone(&Amsterdam).fixed_offset(),
            link,
            guid: field(item, "guid")?,
            description: field(item, "description")?,
        });
    }
    alerts.sort_by_key(|a| std::cmp::Reverse(a.published_at));
    Ok(alerts)
}
