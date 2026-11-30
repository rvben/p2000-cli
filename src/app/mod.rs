mod error;
mod feed;
mod schema;
mod scope;
mod watch;

use clap::{Args, CommandFactory, Parser, Subcommand, ValueEnum};
use error::{Error, Kind};
use serde::Serialize;
use serde_json::json;
use std::ffi::OsString;
use std::io::{self, IsTerminal, Write};
use std::num::NonZeroUsize;
use std::process::ExitCode;
use std::time::Duration;

#[derive(Clone, Copy, ValueEnum, Default)]
enum Format {
    #[default]
    Auto,
    Json,
    Text,
}

impl Format {
    fn is_json(self) -> bool {
        match self {
            Self::Json => true,
            Self::Text => false,
            Self::Auto => !io::stdout().is_terminal(),
        }
    }
}

#[derive(Args, Default)]
struct Filters {
    /// Region slug (see 'regions'), or 'all' for nationwide. Overrides saved region.
    #[arg(long)]
    region: Option<String>,
    /// Select a provider feed by service. Trauma is nationwide only.
    #[arg(long, value_parser = clap::builder::PossibleValuesParser::new(scope::SERVICES.iter().copied()))]
    service: Option<String>,
}

#[derive(Args, Default)]
struct Lookup {
    #[command(flatten)]
    filters: Filters,
    /// Maximum number of alerts, newest first [default: 10].
    #[arg(long)]
    limit: Option<NonZeroUsize>,
}

#[derive(Parser)]
#[command(
    name = "p2000",
    version,
    about,
    disable_help_subcommand = true,
    bin_name = "p2000",
    after_help = "With no command, shows the latest alerts. Run 'p2000 regions' for region slugs and 'p2000 schema' for the machine-readable contract."
)]
struct Cli {
    /// Output format. Auto uses text on a terminal and JSON in a pipe.
    #[arg(short = 'o', long, value_enum, global = true, conflicts_with = "json")]
    output: Option<Format>,
    /// Emit JSON (equivalent to -o json).
    #[arg(long, global = true)]
    json: bool,
    #[command(flatten)]
    lookup: Lookup,
    #[command(subcommand)]
    command: Option<Command>,
}

enum Mode {
    Latest(Option<NonZeroUsize>),
    Watch(Option<NonZeroUsize>),
}

#[derive(Subcommand)]
enum Command {
    /// Read the latest alerts (the default command).
    Latest(Lookup),
    /// Follow new alerts after the first snapshot. Checks RSS every 60 seconds.
    Watch {
        #[command(flatten)]
        filters: Filters,
        /// Stop after emitting this many new alerts (default: until interrupted).
        #[arg(long)]
        count: Option<NonZeroUsize>,
    },
    /// List supported region slugs and names offline.
    Regions,
    /// Print the machine-readable clispec contract.
    Schema,
    /// Generate shell completions offline.
    Completions { shell: clap_complete::Shell },
}

#[derive(Serialize)]
struct Source {
    provider: &'static str,
    feed_url: String,
    license_url: &'static str,
}

#[derive(Serialize)]
struct Report {
    region: String,
    service: Option<String>,
    available: usize,
    alerts: Vec<feed::Alert>,
    source: Source,
}

fn clean(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}') {
                ' '
            } else {
                c
            }
        })
        .collect()
}

fn text_report(report: &Report) -> String {
    let mut lines = vec![format!(
        "{}  |  {}  |  {} of {} alerts",
        report.region,
        report.service.as_deref().unwrap_or("all services"),
        report.alerts.len(),
        report.available
    )];
    for alert in &report.alerts {
        lines.push(format!(
            "{}  {}",
            alert.published_at.format("%Y-%m-%d %H:%M:%S %:z"),
            clean(&alert.title)
        ));
        if let Some(link) = &alert.link {
            lines.push(format!("    {}", clean(link)));
        }
    }
    lines.push(format!(
        "Alarmeringen.nl  {}\nCC BY-NC-ND 3.0  {}",
        report.source.feed_url, report.source.license_url
    ));
    lines.join("\n")
}

fn write_line(out: &mut impl Write, value: &str) -> Result<(), Error> {
    writeln!(out, "{value}").map_err(|e| Kind::Io.error(e))
}

fn json_line(out: &mut impl Write, value: &impl Serialize) -> Result<(), Error> {
    serde_json::to_writer(&mut *out, value).map_err(|e| Kind::Io.error(e))?;
    write_line(out, "")
}

fn execute(
    cli: Cli,
    base: &str,
    timeout: Duration,
    poll_interval: Duration,
    json: bool,
    out: &mut impl Write,
) -> Result<u8, Error> {
    if cli.command.is_some()
        && (cli.lookup.filters.region.is_some()
            || cli.lookup.filters.service.is_some()
            || cli.lookup.limit.is_some())
    {
        return Err(
            Kind::Usage.error("Place feed options after latest or watch, or omit the command.")
        );
    }
    let (filters, mode) = match cli.command {
        Some(Command::Regions) => {
            if json {
                let regions: Vec<_> = scope::REGIONS
                    .iter()
                    .map(|(slug, name)| json!({"slug":slug,"name":name}))
                    .collect();
                json_line(out, &regions)?;
            } else {
                for (slug, name) in scope::REGIONS {
                    write_line(out, &format!("{slug:24} {name}"))?;
                }
            }
            return Ok(0);
        }
        Some(Command::Schema) => {
            if json {
                json_line(out, &schema::contract())?;
            } else {
                write_line(
                    out,
                    &serde_json::to_string_pretty(&schema::contract())
                        .map_err(|e| Kind::Io.error(e))?,
                )?;
            }
            return Ok(0);
        }
        Some(Command::Completions { shell }) => {
            let mut bytes = Vec::new();
            clap_complete::generate(shell, &mut Cli::command(), "p2000", &mut bytes);
            out.write_all(&bytes).map_err(|e| Kind::Io.error(e))?;
            return Ok(0);
        }
        Some(Command::Watch { filters, count }) => (filters, Mode::Watch(count)),
        Some(Command::Latest(lookup)) => (lookup.filters, Mode::Latest(lookup.limit)),
        None => (cli.lookup.filters, Mode::Latest(cli.lookup.limit)),
    };
    let region = scope::region(filters.region)?;
    let path = scope::feed_path(&region, filters.service.as_deref())?;
    let source = Source {
        provider: "Alarmeringen.nl",
        feed_url: format!("{PROVIDER}{path}"),
        license_url: feed::LICENSE,
    };
    let mut reader = feed::Reader::new(format!("{base}{path}"), timeout);
    let mut alerts = reader
        .read()?
        .ok_or_else(|| Kind::Http.error("Missing initial feed snapshot."))?;
    let limit = match mode {
        Mode::Watch(count) => {
            return watch::follow(
                &mut reader,
                alerts,
                &source,
                count,
                poll_interval,
                json,
                out,
            );
        }
        Mode::Latest(limit) => limit,
    };
    let available = alerts.len();
    alerts.truncate(limit.map_or(10, NonZeroUsize::get));
    let report = Report {
        region,
        service: filters.service,
        available,
        alerts,
        source,
    };
    if json {
        json_line(out, &report)?;
    } else {
        write_line(out, &text_report(&report))?;
    }
    Ok(u8::from(available == 0))
}

// Clap can reject the invocation before it returns the user's output selection.
fn error_format(args: &[OsString]) -> Format {
    let mut args = args.iter().skip(1).filter_map(|a| a.to_str());
    let mut format = Format::Auto;
    while let Some(arg) = args.next() {
        if arg == "--" {
            break;
        }
        let value = match arg {
            "--json" => Some("json"),
            "-o" | "--output" => args.next(),
            _ => arg
                .strip_prefix("--output=")
                .or_else(|| arg.strip_prefix("-o").map(|s| s.trim_start_matches('='))),
        };
        if let Some(f) = value.and_then(|v| Format::from_str(v, false).ok()) {
            format = f;
        }
    }
    format
}

pub(crate) fn entry(
    args: Vec<OsString>,
    base: &str,
    timeout: Duration,
    poll_interval: Duration,
) -> ExitCode {
    let stdout = io::stdout();
    let mut out = stdout.lock();
    let (result, format) = match Cli::try_parse_from(&args) {
        Ok(cli) => {
            let format = if cli.json {
                Format::Json
            } else {
                cli.output.unwrap_or_default()
            };
            (
                execute(
                    cli,
                    base,
                    timeout,
                    poll_interval,
                    format.is_json(),
                    &mut out,
                ),
                format,
            )
        }
        Err(e) if !e.use_stderr() => (
            write_line(&mut out, e.to_string().trim_end()).map(|()| 0),
            Format::Auto,
        ),
        Err(e) => (
            Err(Kind::Usage.error(e.to_string().trim_end())),
            error_format(&args),
        ),
    };
    let result = result.and_then(|code| out.flush().map(|()| code).map_err(|e| Kind::Io.error(e)));
    match result {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            if format.is_json() {
                eprintln!("{}", json!({"error":e}));
            } else {
                eprintln!("p2000: {}", clean(&e.message));
            }
            ExitCode::from(e.exit_code)
        }
    }
}

pub(crate) const PROVIDER: &str = feed::BASE;
