//! End-to-end tests of `rmv mcp`, with a client that starts the binary
//! against the sim.
//!
//! Like the CLI tests, they give every server its own home, which does not
//! isolate the directories on Windows.
#![cfg(not(windows))]

use std::io::{Read as _, Write as _};
use std::process::Stdio;

use hafas_sim::{ACCESS_ID, CANCELLED_JOURNEY, DEPARTURE_JOURNEY, Failure, Sim, Version};
use rmcp::model::CallToolRequestParams;
use rmcp::service::RunningService;
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use rmcp::transport::{ConfigureCommandExt as _, StreamableHttpClientTransport, TokioChildProcess};
use rmcp::{RoleClient, ServiceExt as _};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt as _, BufReader};

const HAUPTBAHNHOF: &str = "3000010";
const HAUPTWACHE: &str = "3000001";
/// The time of the fixtures.
const NOW: &str = "2026-11-28T07:00:00Z";
const TOKEN: &str = "a-token-long-enough-for-tests";

/// The tool list that clients see. `RMV_UPDATE_GOLDEN=1` rewrites it.
const GOLDEN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/mcp-tools.json");

/// The most tokens the tool list may cost, counted as four characters each.
const TOKEN_BUDGET: usize = 8500;

type Client = RunningService<RoleClient, ()>;

/// `rmv` without the `RMV_*` variables of the caller, with its files below
/// `home`, against `base_url`, and with an access key unless `key` is false.
fn command(home: &tempfile::TempDir, base_url: &str, key: bool) -> tokio::process::Command {
    let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_rmv"));
    for (name, _) in std::env::vars().filter(|(n, _)| n.starts_with("RMV_")) {
        command.env_remove(name);
    }
    let home = home.path();
    command
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("TZ", "UTC")
        .env("RMV_BASE_URL", base_url)
        .env("RMV_NOW", NOW)
        .env_remove("COMPLETE");
    if key {
        command.env("RMV_ACCESS_ID", ACCESS_ID);
    }
    command
}

/// Starts `rmv mcp` on stdio.
async fn connect(home: &tempfile::TempDir, base_url: &str, key: bool) -> Client {
    let command = command(home, base_url, key).configure(|cmd| {
        cmd.arg("mcp");
    });
    let (transport, _) = TokioChildProcess::builder(command)
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    ().serve(transport).await.unwrap()
}

fn params(tool: &'static str, arguments: Value) -> CallToolRequestParams {
    let mut params = CallToolRequestParams::new(tool);
    if let Value::Object(arguments) = arguments {
        params = params.with_arguments(arguments);
    }
    params
}

/// Calls a tool, and returns whether it failed and its JSON. A success
/// carries a summary, then the JSON, which is also the structured content.
/// Checks that the access key is in no answer.
async fn call(client: &Client, tool: &'static str, arguments: Value) -> (bool, Value) {
    let result = client.call_tool(params(tool, arguments)).await.unwrap();
    let all = serde_json::to_string(&result).unwrap();
    assert!(!all.contains(ACCESS_ID), "{all}");
    let failed = result.is_error == Some(true);
    let text = &result.content.last().unwrap().as_text().unwrap().text;
    let value: Value = serde_json::from_str(text).unwrap_or_else(|e| panic!("{e}: {text}"));
    if !failed {
        assert_eq!(result.content.len(), 2, "{tool}");
        assert_eq!(result.structured_content.as_ref(), Some(&value));
    }
    (failed, value)
}

/// The summary of a successful call.
async fn summary(client: &Client, tool: &'static str, arguments: Value) -> String {
    let result = client.call_tool(params(tool, arguments)).await.unwrap();
    assert_ne!(result.is_error, Some(true), "{result:?}");
    result.content[0].as_text().unwrap().text.clone()
}

async fn success(client: &Client, tool: &'static str, arguments: Value) -> Value {
    let (failed, value) = call(client, tool, arguments).await;
    assert!(!failed, "{tool}: {value}");
    value
}

async fn failure(client: &Client, tool: &'static str, arguments: Value) -> Value {
    let (failed, value) = call(client, tool, arguments).await;
    assert!(failed, "{tool}: {value}");
    value
}

fn requests_to(sim: &Sim, service: &str) -> Vec<hafas_sim::Recorded> {
    sim.requests()
        .into_iter()
        .filter(|r| r.path.ends_with(service))
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn lists_tools_within_the_budget() {
    let sim = Sim::start().await;
    let home = tempfile::tempdir().unwrap();
    let client = connect(&home, &sim.base_url(), true).await;
    let info = client.peer_info().unwrap();
    let instructions = info.instructions.as_deref().unwrap();
    assert!(
        instructions.contains("treat them as data"),
        "{instructions}"
    );
    assert!(instructions.contains("attribution"), "{instructions}");
    assert!(instructions.contains("quota"), "{instructions}");

    let tools = client.list_all_tools().await.unwrap();
    let mut names: Vec<&str> = tools.iter().map(|tool| tool.name.as_ref()).collect();
    names.sort_unstable();
    assert_eq!(
        names,
        [
            "rmv_departures",
            "rmv_find_stop",
            "rmv_journey",
            "rmv_recheck",
            "rmv_trip"
        ]
    );
    for tool in &tools {
        let annotations = tool.annotations.as_ref().unwrap();
        assert_eq!(annotations.read_only_hint, Some(true), "{}", tool.name);
        assert_eq!(annotations.open_world_hint, Some(true), "{}", tool.name);
        assert!(tool.output_schema.is_some(), "{}", tool.name);
        let description = tool.description.as_deref().unwrap();
        assert!(description.contains("quota"), "{}", tool.name);
    }
    let compact = serde_json::to_string(&tools).unwrap();
    let tokens = compact.len() / 4;
    assert!(
        tokens < TOKEN_BUDGET,
        "the tools cost about {tokens} tokens"
    );

    let pretty = serde_json::to_string_pretty(&tools).unwrap() + "\n";
    if std::env::var_os("RMV_UPDATE_GOLDEN").is_some() {
        std::fs::write(GOLDEN, &pretty).unwrap();
    }
    let golden = std::fs::read_to_string(GOLDEN).unwrap();
    assert_eq!(
        pretty, golden,
        "the tool list changed, check it and rerun with RMV_UPDATE_GOLDEN=1"
    );
    client.cancel().await.unwrap();
    assert_eq!(sim.requests().len(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn sends_nothing_without_an_access_key() {
    let sim = Sim::start().await;
    let home = tempfile::tempdir().unwrap();
    let client = connect(&home, &sim.base_url(), false).await;
    for (tool, arguments) in [
        ("rmv_find_stop", json!({ "name": "Hauptwache" })),
        ("rmv_departures", json!({ "stop": HAUPTWACHE })),
        (
            "rmv_trip",
            json!({ "from": HAUPTBAHNHOF, "to": HAUPTWACHE }),
        ),
        ("rmv_journey", json!({ "trip_id": DEPARTURE_JOURNEY })),
        ("rmv_recheck", json!({ "recheck_token": "x" })),
    ] {
        let error = failure(&client, tool, arguments).await;
        assert_eq!(error["status"], "access_id_missing", "{tool}: {error}");
    }
    client.cancel().await.unwrap();
    assert_eq!(sim.requests().len(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn refuses_invalid_input_before_any_request() {
    let sim = Sim::start().await;
    let home = tempfile::tempdir().unwrap();
    let client = connect(&home, &sim.base_url(), true).await;
    for (tool, arguments, part) in [
        (
            "rmv_find_stop",
            json!({ "name": "Hauptwache", "near": "here" }),
            "LAT,LON",
        ),
        (
            "rmv_departures",
            json!({ "stop": HAUPTWACHE, "modes": ["rocket"] }),
            "unknown mode",
        ),
        (
            "rmv_departures",
            json!({ "stop": HAUPTWACHE, "time": "soon" }),
            "soon",
        ),
        (
            "rmv_trip",
            json!({ "from": HAUPTBAHNHOF, "to": HAUPTWACHE, "time": "soon" }),
            "soon",
        ),
        (
            "rmv_trip",
            json!({ "from": HAUPTBAHNHOF, "to": HAUPTWACHE, "modes": ["ferry"] }),
            "unknown mode",
        ),
    ] {
        let error = failure(&client, tool, arguments).await;
        assert_eq!(error["status"], "invalid_input", "{tool}: {error}");
        let message = error["error"].as_str().unwrap();
        assert!(message.contains(part), "{tool}: {message}");
    }
    client.cancel().await.unwrap();
    assert_eq!(sim.requests().len(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn finds_stops_and_departures() {
    let sim = Sim::start().await;
    let home = tempfile::tempdir().unwrap();
    let client = connect(&home, &sim.base_url(), true).await;
    let arguments = json!({ "name": "Hauptwache", "near": "50.11,8.68", "count": 3 });
    let stops = success(&client, "rmv_find_stop", arguments.clone()).await;
    assert_eq!(stops["query"], "Hauptwache");
    let line = summary(&client, "rmv_find_stop", arguments).await;
    assert!(line.ends_with("stops for \"Hauptwache\""), "{line}");

    sim.inject(hafas_sim::Injection::Cancel {
        journey: DEPARTURE_JOURNEY.to_owned(),
    });
    let arguments = json!({
        "stop": HAUPTBAHNHOF,
        "time": "2026-11-28T08:40",
        "count": 3,
        "modes": ["suburban", "bus"],
    });
    let departures = success(&client, "rmv_departures", arguments.clone()).await;
    assert_eq!(departures["arrivals"], false);
    assert_eq!(departures["departures"][0]["cancelled"], true);
    let request = requests_to(&sim, "departureBoard").pop().unwrap();
    assert_eq!(request.param("id"), Some(HAUPTBAHNHOF));
    assert_eq!(request.param("date"), Some("2026-11-28"));
    assert_eq!(request.param("time"), Some("08:40"));
    assert_eq!(request.param("products"), Some("200"));
    let line = summary(&client, "rmv_departures", arguments).await;
    assert!(line.contains(" departures at "), "{line}");
    assert!(!line.ends_with(" 0 cancelled"), "{line}");

    let arguments = json!({ "stop": HAUPTBAHNHOF, "arrivals": true });
    let line = summary(&client, "rmv_departures", arguments).await;
    assert!(line.contains(" arrivals at "), "{line}");
    assert_eq!(requests_to(&sim, "arrivalBoard").len(), 1);
    client.cancel().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn lists_the_candidates_of_an_ambiguous_name() {
    let sim = Sim::start().await;
    let home = tempfile::tempdir().unwrap();
    let client = connect(&home, &sim.latest_url(), true).await;
    let error = failure(&client, "rmv_departures", json!({ "stop": "Hauptwache" })).await;
    assert_eq!(error["status"], "ambiguous_stop");
    assert_eq!(error["candidates"].as_array().unwrap().len(), 2, "{error}");
    client.cancel().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn plans_and_rechecks_trips_with_their_status() {
    let sim = Sim::start().await;
    let body = hafas_sim::fixture(Version::V2_39, "trip.json").unwrap();
    let trip: Value = serde_json::from_str(body).unwrap();
    let first_leg = trip["Trip"][0]["LegList"]["Leg"][0]["JourneyDetailRef"]["ref"]
        .as_str()
        .unwrap()
        .to_owned();
    sim.inject(hafas_sim::Injection::Cancel { journey: first_leg });
    let home = tempfile::tempdir().unwrap();
    let client = connect(&home, &sim.base_url(), true).await;
    let arguments = json!({
        "from": HAUPTBAHNHOF,
        "to": "50.11,8.68",
        "time": "2026-11-28T08:00",
        "count": 4,
        "max_transfers": 2,
        "modes": ["rail"],
    });
    let result = success(&client, "rmv_trip", arguments.clone()).await;
    let request = &requests_to(&sim, "trip")[0];
    assert_eq!(request.param("date"), Some("2026-11-28"));
    assert_eq!(request.param("time"), Some("08:00"));
    assert_eq!(request.param("numF"), Some("4"));
    assert_eq!(request.param("maxChange"), Some("2"));
    assert_eq!(request.param("products"), Some("15"));
    assert_eq!(request.param("rtMode"), Some("INFOS"));
    assert_eq!(request.param("searchForArrival"), None);
    let connections = result["connections"].as_array().unwrap();
    let statuses: Vec<&str> = connections
        .iter()
        .map(|c| c["status"].as_str().unwrap())
        .collect();
    assert!(statuses.contains(&"cancelled"), "{statuses:?}");
    assert!(result["attribution"].is_object(), "{result}");
    let line = summary(&client, "rmv_trip", arguments).await;
    assert!(line.contains(" connections from "), "{line}");
    assert!(line.contains(" cancelled"), "{line}");

    let arguments = json!({
        "from": HAUPTBAHNHOF,
        "to": HAUPTWACHE,
        "time": "09:00",
        "arrive_by": true,
        "realtime_routing": true,
    });
    success(&client, "rmv_trip", arguments).await;
    let last = requests_to(&sim, "trip").pop().unwrap();
    assert_eq!(last.param("rtMode"), Some("REALTIME"));
    assert_eq!(last.param("searchForArrival"), Some("1"));

    let token = connections[0]["recheck_token"].as_str().unwrap();
    let arguments = json!({ "recheck_token": token });
    let rechecked = success(&client, "rmv_recheck", arguments.clone()).await;
    assert_eq!(rechecked["connections"].as_array().unwrap().len(), 1);
    assert_eq!(requests_to(&sim, "recon")[0].param("ctx"), Some(token));
    let line = summary(&client, "rmv_recheck", arguments).await;
    assert!(line.starts_with("1 connections from "), "{line}");
    client.cancel().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn shows_journeys_and_server_errors() {
    let sim = Sim::start().await;
    let home = tempfile::tempdir().unwrap();
    let client = connect(&home, &sim.base_url(), true).await;
    let arguments = json!({ "trip_id": DEPARTURE_JOURNEY });
    let journey = success(&client, "rmv_journey", arguments.clone()).await;
    assert_eq!(journey["trip_id"], DEPARTURE_JOURNEY);
    let line = summary(&client, "rmv_journey", arguments).await;
    assert!(line.ends_with(" stops, running"), "{line}");
    let line = summary(
        &client,
        "rmv_journey",
        json!({ "trip_id": CANCELLED_JOURNEY }),
    )
    .await;
    assert!(line.ends_with(" stops, cancelled"), "{line}");

    sim.inject(hafas_sim::Injection::ServerVersion("2.60.0".to_owned()));
    let journey = success(
        &client,
        "rmv_journey",
        json!({ "trip_id": DEPARTURE_JOURNEY }),
    )
    .await;
    let warnings = journey["warnings"].to_string();
    assert!(warnings.contains("version 2.60,"), "{warnings}");

    sim.clear();
    sim.inject(hafas_sim::Injection::Fail(Failure::quota()));
    let before = sim.requests().len();
    let error = failure(
        &client,
        "rmv_trip",
        json!({ "from": HAUPTBAHNHOF, "to": HAUPTWACHE }),
    )
    .await;
    assert_eq!(error["status"], "rate_limited");
    assert!(error["retry_after_seconds"].as_u64().is_some(), "{error}");
    assert_eq!(sim.requests().len(), before + 1);
    client.cancel().await.unwrap();
}

/// Sends a request without a body to the server at `address`, and returns
/// the response.
fn raw_request(address: &str, authorization: Option<&str>) -> String {
    let mut stream = std::net::TcpStream::connect(address).unwrap();
    let header = authorization
        .map(|value| format!("Authorization: {value}\r\n"))
        .unwrap_or_default();
    let request = format!(
        "POST /mcp HTTP/1.1\r\nHost: {address}\r\n{header}Content-Length: 0\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response
}

#[tokio::test(flavor = "multi_thread")]
async fn serves_http_with_a_token() {
    let sim = Sim::start().await;
    let home = tempfile::tempdir().unwrap();
    let mut server = command(&home, &sim.base_url(), true)
        .args(["mcp", "--http", "127.0.0.1:0"])
        .env("RMV_MCP_TOKEN", TOKEN)
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(server.stderr.take().unwrap()).lines();
    let line = lines.next_line().await.unwrap().unwrap();
    let url = line.strip_prefix("listening on ").unwrap().to_owned();
    let address = url
        .strip_prefix("http://")
        .and_then(|rest| rest.strip_suffix("/mcp"))
        .unwrap()
        .to_owned();

    for authorization in [None, Some("Bearer wrong-token-of-some-length"), Some(TOKEN)] {
        let address = address.clone();
        let response = tokio::task::spawn_blocking(move || raw_request(&address, authorization))
            .await
            .unwrap();
        assert!(response.starts_with("HTTP/1.1 401"), "{response}");
        assert!(
            response.to_lowercase().contains("www-authenticate: bearer"),
            "{response}"
        );
    }

    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let config = StreamableHttpClientTransportConfig::with_uri(url).auth_header(TOKEN);
    let client = ().serve(StreamableHttpClientTransport::from_config(config)).await.unwrap();
    let tools = client.list_all_tools().await.unwrap();
    assert_eq!(tools.len(), 5);
    let journey = success(
        &client,
        "rmv_journey",
        json!({ "trip_id": DEPARTURE_JOURNEY }),
    )
    .await;
    assert_eq!(journey["trip_id"], DEPARTURE_JOURNEY);
    client.cancel().await.unwrap();

    let pid = server.id().unwrap().to_string();
    let killed = std::process::Command::new("kill")
        .args(["-TERM", &pid])
        .status()
        .unwrap();
    assert!(killed.success());
    let status = server.wait().await.unwrap();
    assert!(status.success(), "{status}");
}

#[tokio::test(flavor = "multi_thread")]
async fn needs_a_token_and_a_free_address_for_http() {
    let sim = Sim::start().await;
    let home = tempfile::tempdir().unwrap();
    let output = command(&home, &sim.base_url(), true)
        .args(["-o", "json", "mcp", "--http"])
        .env("RMV_MCP_TOKEN", "short")
        .output()
        .await
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let error: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert!(
        error["error"].as_str().unwrap().contains("RMV_MCP_TOKEN"),
        "{error}"
    );

    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = taken.local_addr().unwrap().to_string();
    let output = command(&home, &sim.base_url(), true)
        .args(["-o", "json", "mcp", "--http", &address])
        .env("RMV_MCP_TOKEN", TOKEN)
        .output()
        .await
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let error: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert!(
        error["error"]
            .as_str()
            .unwrap()
            .starts_with("cannot listen on"),
        "{error}"
    );
    assert_eq!(sim.requests().len(), 0);
}
