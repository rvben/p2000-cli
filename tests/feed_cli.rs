//! Build the production entry point in a test executable. Only this executable can
//! select the local fixture port. The installed binary always selects the provider.
#[path = "../src/app/mod.rs"]
mod app;
use std::{
    env,
    process::{Command, ExitCode},
    time::Duration,
};

fn main() -> ExitCode {
    if let Some(port) = env::var_os("P2000_FIXTURE_PORT") {
        let port: u16 = port.to_str().unwrap().parse().unwrap();
        let timeout = env::var("P2000_FIXTURE_TIMEOUT_MS")
            .unwrap()
            .parse()
            .unwrap();
        return app::entry(
            env::args_os().collect(),
            &format!("http://127.0.0.1:{port}/feeds/"),
            Duration::from_millis(timeout),
            Duration::from_millis(40),
        );
    }
    let status = Command::new("python3")
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/feed_cli.py"))
        .arg(env::current_exe().unwrap())
        .arg(env!("CARGO_BIN_EXE_p2000"))
        .status()
        .unwrap();
    ExitCode::from(status.code().unwrap_or(1) as u8)
}
