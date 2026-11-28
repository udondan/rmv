//! `rmv`: CLI for connections and departures in the area of the
//! Rhein-Main-Verkehrsverbund (RMV), with realtime status, from the RMV
//! HAFAS API.
//!
//! Every request needs an access key of the RMV, so nothing is sent until
//! one is configured.

mod completion;
mod logging;
mod mcp;
mod output;
mod settings;
mod text;
mod time;

use std::io::{self, IsTerminal as _, Write as _};
use std::net::SocketAddr;
use std::process::ExitCode;
use std::sync::Arc;

use clap::{ArgAction, Args, CommandFactory as _, Parser, Subcommand};
use jiff::Timestamp;
use rmv_core::config::Settings;
use rmv_core::{Config, DeparturesQuery, Rmv, StopsQuery, TripQuery};

use crate::output::Format;

/// The product in the User-Agent.
const PRODUCT: &str = concat!("rmv/", env!("CARGO_PKG_VERSION"));

/// Sets the current time, as RFC 3339, for the status of connections and for
/// times like `07:50`. For tests, and to see what the status would be at
/// another time.
const ENV_NOW: &str = "RMV_NOW";

/// Connections and departures in the RMV area with realtime status, from
/// the RMV API.
///
/// Every request needs an access key of the RMV: set it once with `rmv
/// config set access_id -` (reads it from stdin), or with `RMV_ACCESS_ID`.
/// Stops are given by ID, or by a name that fits exactly one stop.
#[derive(Debug, Parser)]
#[command(name = "rmv", version, about)]
struct Cli {
    #[command(flatten)]
    global: Global,
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Args)]
struct Global {
    /// How to print results: text, JSON or YAML.
    ///
    /// JSON is the default when the output is not a terminal. Errors are
    /// printed in the same format on stderr.
    #[arg(short, long, global = true, value_enum, env = "RMV_OUTPUT")]
    output: Option<Format>,
    /// Log the requests to stderr: -v, -vv.
    ///
    /// `RMV_LOG` sets the level instead, like `debug`, also per crate like
    /// `hafas=debug`, and `RMV_LOG_FILE` writes the log to a file too. The
    /// log never holds the access key.
    #[arg(short, long, global = true, action = ArgAction::Count)]
    verbose: u8,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Find stops by name, with their IDs.
    Stops {
        /// The name, or a part of it.
        name: String,
        /// Prefer stops near this place, like `50.11,8.68`.
        #[arg(long, value_name = "LAT,LON", value_parser = coordinates)]
        near: Option<(f64, f64)>,
        /// The most stops to show, up to 20.
        #[arg(long, default_value_t = 10)]
        count: u32,
    },
    /// The next departures or arrivals at a stop.
    Departures {
        /// The stop: its ID, or a name that fits one stop.
        stop: String,
        /// From this time: HH:MM today, a local time like 2026-11-28T07:50,
        /// or RFC 3339. Local times are in Europe/Berlin. Defaults to now.
        #[arg(long, value_parser = time::arg)]
        time: Option<Timestamp>,
        /// How many departures to ask for, up to 100. The API can return
        /// more, like all that leave in the same minute.
        #[arg(long, default_value_t = 10)]
        count: u32,
        /// Arrivals instead of departures.
        #[arg(long)]
        arrivals: bool,
        /// Only these modes, like `suburban,bus`. Separate them with commas.
        #[arg(long, value_delimiter = ',', value_parser = mode)]
        modes: Vec<String>,
        /// The next page, from `page_cursor` of a result.
        #[arg(long)]
        page_cursor: Option<String>,
    },
    /// Connections between two stops or places, each with its status.
    ///
    /// The status is one of `ok`, `delayed`, `cancelled`, `unreachable` (a transfer
    /// is missed or the first ride has left) and `no_realtime`. Each
    /// connection has a `recheck_token` for `rmv recheck`.
    Trip {
        /// Where from: a stop ID, a stop name that fits one stop, or
        /// `LAT,LON`.
        from: String,
        /// Where to, like `from`.
        to: String,
        /// Arrive by this time: HH:MM today, a local time or RFC 3339.
        #[arg(long, value_parser = time::arg, conflicts_with = "depart")]
        arrive: Option<Timestamp>,
        /// Depart at this time, like `--arrive`. Defaults to now.
        #[arg(long, value_parser = time::arg)]
        depart: Option<Timestamp>,
        /// How many connections to ask for, up to 6.
        #[arg(long, default_value_t = 5)]
        count: u32,
        /// Only these modes, like `regional_rail,suburban`.
        #[arg(long, value_delimiter = ',', value_parser = mode)]
        modes: Vec<String>,
        /// The most transfers, up to 11.
        #[arg(long)]
        max_transfers: Option<u32>,
        /// The page before or after, from `page_cursor` of a result.
        #[arg(long)]
        page_cursor: Option<String>,
        /// Route on the realtime timetable. Cancelled rides and missed
        /// transfers then drop out instead of being reported.
        #[arg(long)]
        realtime_routing: bool,
    },
    /// A trip with all its stops, by its ID from `departures` or `trip`.
    Journey {
        /// The trip ID.
        trip_id: String,
    },
    /// One connection again, with its current status, by its
    /// `recheck_token` from `trip`.
    Recheck {
        /// The `recheck_token` of a connection.
        token: String,
    },
    /// Serve the commands as tools of an MCP server, on stdin and stdout.
    ///
    /// All tools only read. A missing access key is reported by each tool
    /// call, with the status `access_id_missing`.
    Mcp {
        /// Serve streamable HTTP at `/mcp` on this address instead, like
        /// `127.0.0.1:8080`. Every request then needs `Authorization: Bearer`
        /// with the token from `RMV_MCP_TOKEN`, of at least 16 characters.
        #[arg(long, value_name = "ADDRESS", num_args = 0..=1, default_missing_value = "127.0.0.1:8080")]
        http: Option<SocketAddr>,
    },
    /// Show and change the configuration file.
    #[command(subcommand)]
    Config(ConfigCommand),
    /// Print the completion script for a shell.
    ///
    /// The script calls `rmv` from the `PATH` on every completion, which
    /// never contacts the RMV API. Load the script from rmv when the shell
    /// starts, as shown below, so that it follows updates.
    #[command(after_help = completion::INSTALL)]
    Completion {
        /// The shell, by name or by path like `$SHELL`.
        #[arg(value_parser = completion::ShellParser, env = "SHELL", hide_env_values = true, allow_hyphen_values = true)]
        shell: completion::Shell,
    },
}

#[derive(Debug, Subcommand)]
enum ConfigCommand {
    /// The settings in effect, with the environment variables applied. The
    /// access key is never shown.
    Show,
    /// The path of the configuration file.
    Path,
    /// One value of the configuration file. Prints nothing if it is unset,
    /// and only that it is set for the access key.
    Get {
        #[arg(value_parser = clap::builder::PossibleValuesParser::new(Settings::KEYS))]
        key: String,
    },
    /// Set a value in the configuration file. `-` reads the value from
    /// stdin, so that the access key stays out of the shell history.
    Set {
        #[arg(value_parser = clap::builder::PossibleValuesParser::new(Settings::KEYS))]
        key: String,
        #[arg(allow_hyphen_values = true)]
        value: String,
    },
    /// Remove a value from the configuration file, so that its default
    /// applies.
    Unset {
        #[arg(value_parser = clap::builder::PossibleValuesParser::new(Settings::KEYS))]
        key: String,
    },
}

/// Parses a mode, like `suburban`.
fn mode(input: &str) -> Result<String, String> {
    let name = input.trim().to_ascii_uppercase();
    let known = rmv_core::modes::names();
    if known.contains(&name.as_str()) {
        Ok(name)
    } else {
        Err(format!(
            "unknown mode, known are: {}",
            known.join(", ").to_lowercase()
        ))
    }
}

/// Parses `LAT,LON`.
fn coordinates(input: &str) -> Result<(f64, f64), String> {
    rmv_core::resolve::coordinates(input)
        .ok_or_else(|| format!("{input:?} is not LAT,LON like 50.11,8.68"))
}

/// The environment variables.
fn env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    completion::complete(Cli::command);
    let cli = Cli::parse();
    let format = cli
        .global
        .output
        .unwrap_or_else(|| Format::for_terminal(io::stdout().is_terminal()));
    let result = match logging::init(cli.global.verbose) {
        Ok(()) => run(cli.command, format).await,
        Err(error) => Err(error),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let _ = io::stdout().flush();
            let body = output::failure(&error);
            let stderr = &mut io::stderr().lock();
            let _ = match format {
                Format::Text => text::error(&body, stderr),
                Format::Json => output::json(&body, stderr),
                Format::Yaml => output::yaml(&body, stderr),
            };
            ExitCode::FAILURE
        }
    }
}

/// The time from `RMV_NOW`, if it is set.
fn fixed_now() -> anyhow::Result<Option<Timestamp>> {
    env(ENV_NOW)
        .map(|now| {
            now.parse()
                .map_err(|error| anyhow::anyhow!("invalid {ENV_NOW} {now:?}: {error}"))
        })
        .transpose()
}

/// The client. Fails without an access key, before any request.
fn service() -> anyhow::Result<Rmv> {
    let config = Config::load(&env).map_err(rmv_core::Error::from)?;
    let service = Rmv::new(&config, PRODUCT)?;
    Ok(match fixed_now()? {
        Some(now) => service.with_clock(Arc::new(move || now)),
        None => service,
    })
}

/// Adds a warning to `warnings` if a newer version of the API answered than
/// this version of `rmv` was tested with. One process runs one command, so
/// this warns once per process.
fn note_version(service: &Rmv, warnings: &mut Vec<String>) {
    if let Some(version) = service.newer_version() {
        warnings.push(format!(
            "the API answered with version {version}, newer than this version of rmv \
             knows: some data may be missing; an update of rmv may help"
        ));
    }
}

async fn run(command: Command, format: Format) -> anyhow::Result<()> {
    // Not locked: the MCP server writes to stdout itself, which a lock held
    // here would block.
    let out = &mut io::stdout();
    match command {
        Command::Stops { name, near, count } => {
            let query = StopsQuery {
                text: name,
                near,
                count,
            };
            let service = service()?;
            let mut result = service.find_stops(&query).await?;
            note_version(&service, &mut result.warnings);
            output::show(&result, format, out, text::stops)
        }
        Command::Departures {
            stop,
            time,
            count,
            arrivals,
            modes,
            page_cursor,
        } => {
            let query = DeparturesQuery {
                stop,
                time,
                count,
                arrivals,
                modes,
                page_cursor,
            };
            let service = service()?;
            let mut result = service.departures(&query).await?;
            note_version(&service, &mut result.warnings);
            output::show(&result, format, out, text::departures)
        }
        Command::Trip {
            from,
            to,
            arrive,
            depart,
            count,
            modes,
            max_transfers,
            page_cursor,
            realtime_routing,
        } => {
            let query = TripQuery {
                from,
                to,
                time: arrive.or(depart),
                arrive_by: arrive.is_some(),
                count,
                modes,
                max_transfers,
                page_cursor,
                realtime_routing,
            };
            let service = service()?;
            let mut result = service.trip(&query).await?;
            note_version(&service, &mut result.warnings);
            output::show(&result, format, out, text::trip)
        }
        Command::Journey { trip_id } => {
            let service = service()?;
            let mut result = service.journey(&trip_id).await?;
            note_version(&service, &mut result.warnings);
            output::show(&result, format, out, text::journey)
        }
        Command::Recheck { token } => {
            let service = service()?;
            let mut result = service.recheck(&token).await?;
            note_version(&service, &mut result.warnings);
            output::show(&result, format, out, text::trip)
        }
        Command::Mcp { http } => {
            let service = service().map_err(|error| output::failure(&error));
            match http {
                Some(address) => mcp::http(service, address, env(mcp::ENV_TOKEN)).await,
                None => mcp::stdio(service).await,
            }
        }
        Command::Config(command) => settings::run(command, &mut io::stdin().lock(), format, out),
        Command::Completion { shell } => Ok(completion::script(shell, out)?),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_modes_and_places() {
        assert_eq!(mode(" suburban").unwrap(), "SUBURBAN");
        assert_eq!(mode("REGIONAL_RAIL").unwrap(), "REGIONAL_RAIL");
        assert!(mode("rocket").unwrap_err().contains("suburban"));
        assert_eq!(coordinates("50.11,8.68").unwrap(), (50.11, 8.68));
        assert!(coordinates("Hauptwache").is_err());
    }

    #[test]
    fn checks_the_commands() {
        Cli::command().debug_assert();
    }
}
