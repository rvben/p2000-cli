mod app;
use std::{process::ExitCode, time::Duration};

fn main() -> ExitCode {
    app::entry(
        std::env::args_os().collect(),
        app::PROVIDER,
        Duration::from_secs(10),
        Duration::from_secs(60),
    )
}
