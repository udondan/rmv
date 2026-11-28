//! End-to-end tests of the `rmv` binary against the sim.
//!
//! The tests give every run its own home through `HOME` and the XDG
//! variables. Windows takes the directories from the system instead, so
//! there the tests would share the real ones, and they do not run.
#![cfg(not(windows))]

use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use hafas_sim::{ACCESS_ID, DEPARTURE_JOURNEY, Failure, Injection, Sim, Version};
use serde_json::Value;

const HAUPTBAHNHOF: &str = "3000010";
const HAUPTWACHE: &str = "3000001";
/// The time of the fixtures.
const NOW: &str = "2026-11-28T07:00:00Z";
const ATTRIBUTION: &str =
    "Daten: Rhein-Main-Verkehrsverbund (RMV), https://www.rmv.de/s/de/rmv-open-data";

/// A home for one test: the configuration lives below it.
struct Home {
    dir: tempfile::TempDir,
}

impl Home {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
        }
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    /// `rmv` without the `RMV_*` variables of the caller, with its files
    /// below the home.
    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_rmv"));
        for (name, _) in std::env::vars().filter(|(n, _)| n.starts_with("RMV_")) {
            command.env_remove(name);
        }
        let home = self.path();
        command
            .env("HOME", home)
            .env("XDG_CONFIG_HOME", home.join("config"))
            .env("TZ", "UTC")
            .env_remove("COMPLETE");
        command
    }

    /// `rmv` against the API of `base_url`, with an access key.
    fn against(&self, base_url: &str, args: &[&str]) -> Command {
        let mut command = self.command();
        command
            .env("RMV_ACCESS_ID", ACCESS_ID)
            .env("RMV_BASE_URL", base_url)
            .env("RMV_NOW", NOW)
            .args(args);
        command
    }

    /// Runs `rmv` against the sim, with an access key.
    async fn run(&self, sim: &Sim, args: &[&str]) -> Output {
        run(self.against(&sim.base_url(), args)).await
    }

    async fn json(&self, sim: &Sim, args: &[&str]) -> Value {
        let mut all = vec!["-o", "json"];
        all.extend(args);
        let output = self.run(sim, &all).await;
        assert!(output.status.success(), "{}", stderr(&output));
        serde_json::from_slice(&output.stdout).unwrap()
    }
}

/// Runs the command off the runtime, so that the sim can answer. Checks
/// that the access key is not in the output.
async fn run(mut command: Command) -> Output {
    let output = tokio::task::spawn_blocking(move || command.output().expect("run rmv"))
        .await
        .unwrap();
    for stream in [stdout(&output), stderr(&output)] {
        assert!(!stream.contains(ACCESS_ID), "{stream}");
    }
    output
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn error(output: &Output) -> Value {
    assert_eq!(output.status.code(), Some(1), "{}", stderr(output));
    serde_json::from_slice(&output.stderr).unwrap_or_else(|e| panic!("{e}: {}", stderr(output)))
}

fn requests_to(sim: &Sim, service: &str) -> Vec<hafas_sim::Recorded> {
    sim.requests()
        .into_iter()
        .filter(|r| r.path.ends_with(service))
        .collect()
}

#[tokio::test]
async fn sends_nothing_without_an_access_key() {
    let sim = Sim::start().await;
    let home = Home::new();
    let mut command = home.command();
    command.env("RMV_BASE_URL", sim.base_url()).args([
        "-o",
        "json",
        "departures",
        HAUPTWACHE,
    ]);
    let output = run(command).await;
    assert_eq!(stdout(&output), "");
    let error = error(&output);
    assert_eq!(error["status"], "access_id_missing");
    assert!(
        error["error"]
            .as_str()
            .unwrap()
            .contains("config set access_id")
    );
    assert_eq!(sim.requests().len(), 0);
    // As text, too.
    let mut command = home.command();
    command.args(["-o", "text", "trip", HAUPTWACHE, HAUPTBAHNHOF]);
    let output = run(command).await;
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).starts_with("Error: no access key configured"),
        "{}",
        stderr(&output)
    );
}

#[tokio::test]
async fn finds_stops() {
    let sim = Sim::start().await;
    let home = Home::new();
    let result = home
        .json(&sim, &["stops", "Hauptwache", "--near", "50.11,8.68"])
        .await;
    assert_eq!(result["query"], "Hauptwache");
    assert_eq!(result["stops"][0]["id"], HAUPTWACHE);
    assert_eq!(
        result["attribution"]["text"],
        "Daten: Rhein-Main-Verkehrsverbund (RMV)"
    );
    assert_eq!(result["warnings"], serde_json::json!([]));
    let request = &sim.requests()[0];
    assert_eq!(request.param("input"), Some("Hauptwache"));
    let text = stdout(&home.run(&sim, &["-o", "text", "stops", "Hauptwache"]).await);
    assert!(text.starts_with("Frankfurt (Main) Hauptwache"), "{text}");
    assert!(text.contains(&format!("  {HAUPTWACHE}\n")), "{text}");
    assert!(text.ends_with(&format!("{ATTRIBUTION}\n")), "{text}");
}

#[tokio::test]
async fn lists_departures() {
    let sim = Sim::start().await;
    sim.inject(Injection::Cancel {
        journey: DEPARTURE_JOURNEY.to_owned(),
    });
    let home = Home::new();
    let result = home
        .json(
            &sim,
            &[
                "departures",
                HAUPTBAHNHOF,
                "--time",
                "08:40",
                "--modes",
                "suburban,bus",
                "--count",
                "3",
            ],
        )
        .await;
    assert_eq!(result["arrivals"], false);
    assert_eq!(result["departures"][0]["cancelled"], true);
    let request = &requests_to(&sim, "departureBoard")[0];
    assert_eq!(request.param("id"), Some(HAUPTBAHNHOF));
    assert_eq!(request.param("date"), Some("2026-11-28"));
    assert_eq!(request.param("time"), Some("08:40"));
    assert_eq!(request.param("maxJourneys"), Some("3"));
    assert_eq!(request.param("products"), Some("200"));
    let output = home
        .run(
            &sim,
            &["-o", "text", "departures", HAUPTBAHNHOF, "--arrivals"],
        )
        .await;
    let text = stdout(&output);
    assert!(text.starts_with("Arrivals at "), "{text}");
    assert!(text.ends_with(&format!("{ATTRIBUTION}\n")), "{text}");
    assert_eq!(requests_to(&sim, "arrivalBoard").len(), 1);
    // An unknown mode is refused by the command line.
    let output = home
        .run(&sim, &["departures", HAUPTBAHNHOF, "--modes", "ferry"])
        .await;
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("suburban"), "{}", stderr(&output));
}

#[tokio::test]
async fn an_ambiguous_name_lists_the_candidates() {
    let sim = Sim::start().await;
    let home = Home::new();
    let latest = sim.latest_url();
    let output = run(home.against(&latest, &["-o", "yaml", "departures", "Hauptwache"])).await;
    assert_eq!(output.status.code(), Some(1));
    let error: Value = serde_saphyr::from_str(&stderr(&output)).unwrap();
    assert_eq!(error["status"], "ambiguous_stop");
    assert_eq!(error["candidates"].as_array().unwrap().len(), 2);
    let output = run(home.against(&latest, &["-o", "text", "departures", "Hauptwache"])).await;
    let text = stderr(&output);
    assert!(text.contains("Candidates:\n"), "{text}");
    assert!(text.contains(HAUPTWACHE), "{text}");
}

#[tokio::test]
async fn plans_and_rechecks_trips() {
    let sim = Sim::start().await;
    let home = Home::new();
    let args = [
        "trip",
        HAUPTBAHNHOF,
        "50.11,8.68",
        "--depart",
        "2026-11-28T08:00",
        "--count",
        "4",
        "--max-transfers",
        "2",
        "--modes",
        "rail",
    ];
    let result = home.json(&sim, &args).await;
    let request = &requests_to(&sim, "trip")[0];
    assert_eq!(request.param("date"), Some("2026-11-28"));
    assert_eq!(request.param("time"), Some("08:00"));
    assert_eq!(request.param("numF"), Some("4"));
    assert_eq!(request.param("maxChange"), Some("2"));
    assert_eq!(request.param("products"), Some("15"));
    assert_eq!(request.param("rtMode"), Some("INFOS"));
    assert_eq!(request.param("searchForArrival"), None);
    let connections = result["connections"].as_array().unwrap();
    assert!(!connections.is_empty());
    // The same result as YAML.
    let mut yaml_args = vec!["-o", "yaml"];
    yaml_args.extend(args);
    let output = home.run(&sim, &yaml_args).await;
    let yaml: Value = serde_saphyr::from_str(&stdout(&output)).unwrap();
    assert_eq!(yaml, result);
    // Arriving by a time, routed on the realtime timetable.
    let output = home
        .run(
            &sim,
            &[
                "-o",
                "text",
                "trip",
                HAUPTBAHNHOF,
                HAUPTWACHE,
                "--arrive",
                "09:00",
                "--realtime-routing",
            ],
        )
        .await;
    let text = stdout(&output);
    assert!(text.starts_with("Frankfurt"), "{text}");
    assert!(text.contains("\n1. "), "{text}");
    assert!(text.ends_with(&format!("{ATTRIBUTION}\n")), "{text}");
    let last = requests_to(&sim, "trip").pop().unwrap();
    assert_eq!(last.param("rtMode"), Some("REALTIME"));
    assert_eq!(last.param("searchForArrival"), Some("1"));
    // The recheck of a connection.
    let token = connections[0]["recheck_token"].as_str().unwrap();
    let rechecked = home.json(&sim, &["recheck", token]).await;
    assert_eq!(rechecked["connections"].as_array().unwrap().len(), 1);
    assert_eq!(requests_to(&sim, "recon")[0].param("ctx"), Some(token));
    let output = home.run(&sim, &["-o", "text", "recheck", token]).await;
    assert!(stdout(&output).contains("\n1. "), "{}", stdout(&output));
    // Arrival and departure exclude each other.
    let output = home
        .run(
            &sim,
            &["trip", "a", "b", "--arrive", "09:00", "--depart", "08:00"],
        )
        .await;
    assert_eq!(output.status.code(), Some(2));
}

#[tokio::test]
async fn shows_delays_and_journeys() {
    let sim = Sim::start().await;
    let home = Home::new();
    let last_delay = |result: &Value| {
        let stops = result["stops"].as_array().unwrap();
        assert!(stops.len() > 1);
        stops.last().unwrap()["arrival"]["delay_minutes"]
            .as_i64()
            .unwrap_or(0)
    };
    let before = home.json(&sim, &["journey", DEPARTURE_JOURNEY]).await;
    // The sim answers every ID with the journey of its fixture.
    let fixture = hafas_sim::fixture(Version::V2_39, "journeyDetail.json").unwrap();
    let detail: Value = serde_json::from_str(fixture).unwrap();
    sim.inject(Injection::Delay {
        journey: detail["ref"].as_str().unwrap().to_owned(),
        minutes: 30,
    });
    let result = home.json(&sim, &["journey", DEPARTURE_JOURNEY]).await;
    assert_eq!(result["trip_id"], DEPARTURE_JOURNEY);
    let delay = last_delay(&result);
    assert_eq!(delay, 30);
    assert_ne!(last_delay(&before), 30);
    let output = home
        .run(&sim, &["-o", "text", "journey", DEPARTURE_JOURNEY])
        .await;
    let text = stdout(&output);
    assert!(text.contains(&format!(" {delay:+}")), "{text}");
    assert!(text.ends_with(&format!("{ATTRIBUTION}\n")), "{text}");
}

#[tokio::test]
async fn reports_a_used_up_quota_without_retrying() {
    let sim = Sim::start().await;
    sim.inject(Injection::Fail(Failure::quota()));
    let home = Home::new();
    let output = home
        .run(&sim, &["-o", "json", "journey", DEPARTURE_JOURNEY])
        .await;
    let error = error(&output);
    assert_eq!(error["status"], "rate_limited");
    assert!(error["retry_after_seconds"].as_u64().is_some(), "{error}");
    assert_eq!(sim.requests().len(), 1);
}

#[tokio::test]
async fn warns_about_a_newer_api_version() {
    let sim = Sim::start().await;
    sim.inject(Injection::ServerVersion("2.60.0".to_owned()));
    let home = Home::new();
    let result = home.json(&sim, &["stops", "Hauptwache"]).await;
    let warnings = result["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].as_str().unwrap().contains("2.60"), "{warnings:?}");
    let output = home
        .run(&sim, &["-o", "text", "journey", DEPARTURE_JOURNEY])
        .await;
    let text = stdout(&output);
    assert_eq!(text.matches("warning: ").count(), 1, "{text}");
    assert!(text.contains("version 2.60"), "{text}");
}

#[tokio::test]
async fn rejects_an_invalid_clock() {
    let sim = Sim::start().await;
    let home = Home::new();
    let mut command = home.against(&sim.base_url(), &["-o", "json", "journey", "x"]);
    command.env("RMV_NOW", "soon");
    let error = error(&run(command).await);
    assert_eq!(error["status"], "error");
    assert!(
        error["error"]
            .as_str()
            .unwrap()
            .starts_with("invalid RMV_NOW")
    );
    assert_eq!(sim.requests().len(), 0);
}

#[test]
fn changes_the_configuration_without_showing_the_key() {
    let home = Home::new();
    let config = |args: &[&str]| {
        let mut command = home.command();
        command.arg("config").args(args);
        let output = command.output().unwrap();
        for stream in [stdout(&output), stderr(&output)] {
            assert!(!stream.contains(ACCESS_ID), "{stream}");
        }
        output
    };
    let path = stdout(&config(&["path"]));
    assert_eq!(
        path.trim_end(),
        home.path()
            .join("config/rmv/config.toml")
            .display()
            .to_string()
    );
    assert_eq!(stdout(&config(&["get", "access_id"])), "");
    let output = config(&["set", "access_id", ACCESS_ID]);
    assert!(
        stdout(&output).starts_with("set access_id in "),
        "{}",
        stderr(&output)
    );
    assert_ne!(stdout(&config(&["get", "access_id"])), "");
    let output = config(&["set", "retries", "1"]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(stdout(&config(&["get", "retries"])), "1\n");
    let output = config(&["-o", "json", "set", "retries", "many"]);
    let error = error(&output);
    assert_eq!(error["status"], "config_error");
    assert!(stderr(&output).contains("retries"), "{}", stderr(&output));
    let shown: Value = serde_json::from_slice(&config(&["-o", "json", "show"]).stdout).unwrap();
    assert_eq!(shown["retries"], 1);
    assert_eq!(shown["base_url"], "https://www.rmv.de/hapi/");
    assert_ne!(shown["access_id"], Value::Null);
    let text = stdout(&config(&["-o", "text", "show"]));
    assert!(text.contains("retries                  1\n"), "{text}");
    assert!(stdout(&config(&["unset", "access_id"])).starts_with("unset access_id in "));
    let text = stdout(&config(&["-o", "text", "show"]));
    assert!(
        text.contains("access_id                (unset)\n"),
        "{text}"
    );
    // Unset, the key is gone from the file.
    let file = std::fs::read_to_string(home.path().join("config/rmv/config.toml")).unwrap();
    assert!(!file.contains(ACCESS_ID), "{file}");
    // An unknown key is refused by the command line.
    assert_eq!(config(&["get", "colour"]).status.code(), Some(2));
}

#[test]
fn reads_the_key_from_stdin() {
    let home = Home::new();
    let mut child = home
        .command()
        .args(["config", "set", "access_id", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(child.stdin.take().unwrap(), "  {ACCESS_ID}  ").unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(!stdout(&output).contains(ACCESS_ID));
    let file = std::fs::read_to_string(home.path().join("config/rmv/config.toml")).unwrap();
    assert!(file.contains(&format!("\"{ACCESS_ID}\"")), "{file}");
}

#[test]
fn a_broken_configuration_is_reported() {
    let home = Home::new();
    let file = home.path().join("broken.toml");
    std::fs::write(&file, format!("access_id = \"{ACCESS_ID}")).unwrap();
    for args in [
        &["-o", "json", "journey", "x"][..],
        &["-o", "json", "config", "show"],
        &["-o", "json", "config", "get", "retries"],
    ] {
        let mut command = home.command();
        command.env("RMV_CONFIG", &file).args(args);
        let output = command.output().unwrap();
        assert!(!stderr(&output).contains(ACCESS_ID), "{}", stderr(&output));
        let error = error(&output);
        assert_eq!(error["status"], "config_error");
        assert!(
            error["error"]
                .as_str()
                .unwrap()
                .contains("is not a valid configuration"),
            "{error}"
        );
    }
}

#[test]
fn prints_completion_scripts() {
    let home = Home::new();
    let output = home
        .command()
        .args(["completion", "/bin/zsh"])
        .output()
        .unwrap();
    assert!(stdout(&output).contains("_rmv"));
    let mut command = home.command();
    command.env("COMPLETE", "fish").args(["--", "rmv", "rech"]);
    let output = command.output().unwrap();
    assert!(stdout(&output).contains("recheck"), "{}", stdout(&output));
}

#[tokio::test]
async fn logs_the_requests_without_the_key() {
    let sim = Sim::start().await;
    let home = Home::new();
    let log = home.path().join("rmv.log");
    // Without RMV_NOW: the real clock.
    let mut command = home.against(&sim.base_url(), &["-vv", "-o", "json", "stops", "Hauptwache"]);
    command.env_remove("RMV_NOW").env("RMV_LOG_FILE", &log);
    let output = run(command).await;
    assert!(output.status.success(), "{}", stderr(&output));
    assert_ne!(stderr(&output), "");
    let logged = std::fs::read_to_string(&log).unwrap();
    assert!(logged.contains("location.name"), "{logged}");
    assert!(!logged.contains(ACCESS_ID), "{logged}");
    // A directory is no log file.
    let mut command = home.command();
    command
        .env("RMV_LOG_FILE", home.path())
        .args(["-v", "-o", "json", "config", "path"]);
    let error = error(&run(command).await);
    assert_eq!(error["status"], "error");
}

#[test]
fn rejects_an_invalid_log_filter() {
    let home = Home::new();
    let mut command = home.command();
    command
        .env("RMV_LOG", "hafas=loud")
        .args(["-o", "json", "config", "path"]);
    let output = command.output().unwrap();
    let error = error(&output);
    assert!(
        error["error"]
            .as_str()
            .unwrap()
            .contains("invalid RMV_LOG"),
        "{error}"
    );
}
