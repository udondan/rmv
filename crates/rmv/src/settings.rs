//! `rmv config`: the configuration file and the settings in effect.
//!
//! The access key is never printed: `show` and `get` only say that one is
//! set.

use std::io::{BufRead, Write};
use std::path::PathBuf;

use anyhow::Context as _;
use rmv_core::Config;
use rmv_core::config::{REDACTED, Settings};
use serde::Serialize;

use crate::ConfigCommand;
use crate::output::{self, Format};

/// The value that reads the value from stdin instead, so that the access
/// key stays out of the shell history.
pub(crate) const STDIN: &str = "-";

/// The settings in effect.
#[derive(Debug, Serialize)]
struct Shown {
    /// The configuration file.
    file: Option<String>,
    /// [`REDACTED`] if set.
    access_id: Option<&'static str>,
    base_url: String,
    timeout_seconds: u64,
    retries: u32,
    delay_threshold_minutes: u32,
}

fn path() -> anyhow::Result<PathBuf> {
    Settings::path(&crate::env)
        .context("the home directory is unknown: set RMV_CONFIG to the configuration file")
}

pub(crate) fn run(
    command: ConfigCommand,
    input: &mut impl BufRead,
    format: Format,
    out: &mut impl Write,
) -> anyhow::Result<()> {
    match command {
        ConfigCommand::Show => {
            let config = Config::load(&crate::env).map_err(rmv_core::Error::from)?;
            let shown = Shown {
                file: Settings::path(&crate::env).map(|path| path.display().to_string()),
                access_id: config.access_id.as_ref().map(|_| REDACTED),
                base_url: config.base_url,
                timeout_seconds: config.timeout.as_secs(),
                retries: config.retries,
                delay_threshold_minutes: config.delay_threshold_minutes,
            };
            output::show(&shown, format, out, show)
        }
        ConfigCommand::Path => Ok(writeln!(out, "{}", path()?.display())?),
        ConfigCommand::Get { key } => {
            let value = Settings::load(&path()?)
                .and_then(|settings| settings.get(&key))
                .map_err(rmv_core::Error::from)?;
            if let Some(value) = value {
                writeln!(out, "{value}")?;
            }
            Ok(())
        }
        ConfigCommand::Set { key, value } => {
            let value = if value == STDIN {
                let mut line = String::new();
                input
                    .read_line(&mut line)
                    .context("cannot read the value from stdin")?;
                line.trim().to_owned()
            } else {
                value
            };
            change(&key, Some(&value), out)
        }
        ConfigCommand::Unset { key } => change(&key, None, out),
    }
}

fn change(key: &str, value: Option<&str>, out: &mut impl Write) -> anyhow::Result<()> {
    let path = path()?;
    let mut settings = Settings::load(&path).map_err(rmv_core::Error::from)?;
    settings
        .set(key, value)
        .and_then(|()| settings.save(&path))
        .map_err(rmv_core::Error::from)?;
    let verb = if value.is_some() { "set" } else { "unset" };
    writeln!(out, "{verb} {key} in {}", path.display())?;
    Ok(())
}

fn show(shown: &Shown, out: &mut impl Write) -> anyhow::Result<()> {
    let unset = || "(unset)".to_owned();
    let rows = [
        ("file", shown.file.clone().unwrap_or_else(unset)),
        (
            "access_id",
            shown.access_id.map_or_else(unset, str::to_owned),
        ),
        ("base_url", shown.base_url.clone()),
        ("timeout_seconds", shown.timeout_seconds.to_string()),
        ("retries", shown.retries.to_string()),
        (
            "delay_threshold_minutes",
            shown.delay_threshold_minutes.to_string(),
        ),
    ];
    for (key, value) in rows {
        writeln!(out, "{key:<24} {value}")?;
    }
    Ok(())
}
