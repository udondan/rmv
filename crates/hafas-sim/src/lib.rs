//! Fake HAFAS ReST server on loopback that serves trimmed RMV responses,
//! for tests.
//!
//! The answers come from `fixtures/`, one set per dialect version: 2.39
//! below `/hapi/` and 2.52 below `/hapi/latest/`, as on the RMV server.
//! [`Injection`]s change them, to produce cancellations, delays and errors on
//! demand. Every request is recorded, so tests can check what was sent, and
//! that nothing was sent.
//!
//! The sim accepts only [`ACCESS_ID`]. It answers a request without a key
//! and one with another key with the errors of the RMV server, but it never
//! repeats the key it was sent.
//!
//! ```no_run
//! # async fn run() {
//! use hafas_sim::{Failure, Injection, Sim};
//!
//! let sim = Sim::start().await;
//! sim.inject(Injection::Fail(Failure::status(503).times(1)));
//! // point the client under test at sim.base_url() or sim.latest_url()
//! assert_eq!(sim.requests().len(), 0);
//! # }
//! ```

use std::future::IntoFuture;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use axum::Router;
use axum::extract::{Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use jiff::SignedDuration;
use jiff::civil::DateTime;
use serde_json::Value;
use tokio::task::JoinHandle;

/// The access key the sim accepts.
pub const ACCESS_ID: &str = "sim-access-id";

/// The journey of `journeyDetail-cancelled.json` (2.39): the tram 17 at
/// 09:10, cancelled. `journeyDetail` answers with that fixture for it.
pub const CANCELLED_JOURNEY: &str = "2|#VN#1#ST#1795783910#PI#0#ZI#36464#TA#0#DA#281126#1S#3001937#1T#910#LS#3001979#LT#939#PU#80#RT#1#CA#BTH#ZE#17#ZB#Tram 17 #PC#5#FR#3001937#FT#910#TO#3001979#TT#939#";

/// The first departure of `departureBoard.json` (2.39): the S2 at 08:40.
pub const DEPARTURE_JOURNEY: &str = "2|#VN#1#ST#1795783910#PI#0#ZI#179619#TA#3#DA#281126#1S#3006101#1T#803#LS#3004647#LT#912#PU#80#RT#1#CA#S42#ZE#S2#ZB#      S2#PC#3#FR#3006101#FT#803#TO#3004647#TT#912#";

/// A dialect version of the API, with its own fixtures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Version {
    /// The production version, below `/hapi/`.
    V2_39,
    /// The version below `/hapi/latest/`.
    V2_52,
}

impl Version {
    /// The dialect version, as the server names it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::V2_39 => "2.39",
            Self::V2_52 => "2.52",
        }
    }
}

/// The services the sim serves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Endpoint {
    LocationName,
    NearbyStops,
    DepartureBoard,
    ArrivalBoard,
    Trip,
    JourneyDetail,
    Recon,
}

impl Endpoint {
    const ALL: [Self; 7] = [
        Self::LocationName,
        Self::NearbyStops,
        Self::DepartureBoard,
        Self::ArrivalBoard,
        Self::Trip,
        Self::JourneyDetail,
        Self::Recon,
    ];

    /// The name of the service, the last segment of its path.
    pub fn service(self) -> &'static str {
        match self {
            Self::LocationName => "location.name",
            Self::NearbyStops => "location.nearbystops",
            Self::DepartureBoard => "departureBoard",
            Self::ArrivalBoard => "arrivalBoard",
            Self::Trip => "trip",
            Self::JourneyDetail => "journeyDetail",
            Self::Recon => "recon",
        }
    }
}

/// A fixture as its path and its text, compiled into the binary.
macro_rules! embed {
    ($path:literal) => {
        ($path, include_str!(concat!("../fixtures/", $path)))
    };
}

/// The fixtures, by path below `fixtures/`.
const FIXTURES: &[(&str, &str)] = &[
    embed!("2.39/arrivalBoard.json"),
    embed!("2.39/departureBoard.json"),
    embed!("2.39/departureBoard-cancellations.json"),
    embed!("2.39/journeyDetail.json"),
    embed!("2.39/journeyDetail-cancelled.json"),
    embed!("2.39/location.name.json"),
    embed!("2.39/location.nearbystops.json"),
    embed!("2.39/recon.json"),
    embed!("2.39/trip.json"),
    embed!("2.39/errors/auth.json"),
    embed!("2.39/errors/auth.xml"),
    embed!("2.39/errors/nokey.xml"),
    embed!("2.52/arrivalBoard.json"),
    embed!("2.52/departureBoard.json"),
    embed!("2.52/journeyDetail.json"),
    embed!("2.52/location.name.json"),
    embed!("2.52/location.nearbystops.json"),
    embed!("2.52/recon.json"),
    embed!("2.52/trip.json"),
    embed!("2.52/errors/auth.json"),
    embed!("2.52/errors/auth.xml"),
    embed!("2.52/errors/nokey.xml"),
];

/// The fixture `name` of `version`, like `trip.json` or `errors/auth.xml`.
pub fn fixture(version: Version, name: &str) -> Option<&'static str> {
    let path = format!("{}/{name}", version.as_str());
    FIXTURES
        .iter()
        .find(|(known, _)| *known == path)
        .map(|(_, body)| *body)
}

/// An error answer, for [`Injection::Fail`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub status: u16,
    /// The HAFAS error code of the body. Without one, the body is the
    /// reason of the status as text.
    pub code: Option<String>,
    /// Whether the HAFAS error is XML instead of JSON.
    pub xml: bool,
    pub retry_after_seconds: Option<u64>,
    /// The service it applies to, or all.
    pub endpoint: Option<Endpoint>,
    /// How many requests it answers, or all.
    pub times: Option<u32>,
}

impl Failure {
    /// An answer with `status` and a body of text.
    pub fn status(status: u16) -> Self {
        Self {
            status,
            code: None,
            xml: false,
            retry_after_seconds: None,
            endpoint: None,
            times: None,
        }
    }

    /// An answer with `status` and a HAFAS error with `code`.
    pub fn api(status: u16, code: &str) -> Self {
        Self {
            code: Some(code.to_owned()),
            ..Self::status(status)
        }
    }

    /// The quota is used up: `API_QUOTA` with 400, as the documentation
    /// says.
    pub fn quota() -> Self {
        Self::api(400, "API_QUOTA")
    }

    /// Too many requests at once: `API_TOO_MANY_REQUESTS` with 429.
    pub fn too_many_requests() -> Self {
        Self::api(429, "API_TOO_MANY_REQUESTS")
    }

    #[must_use]
    pub fn xml(mut self) -> Self {
        self.xml = true;
        self
    }

    #[must_use]
    pub fn retry_after(mut self, seconds: u64) -> Self {
        self.retry_after_seconds = Some(seconds);
        self
    }

    #[must_use]
    pub fn on(mut self, endpoint: Endpoint) -> Self {
        self.endpoint = Some(endpoint);
        self
    }

    #[must_use]
    pub fn times(mut self, times: u32) -> Self {
        self.times = Some(times);
        self
    }

    fn applies_to(&self, endpoint: Endpoint) -> bool {
        self.times != Some(0) && self.endpoint.is_none_or(|target| target == endpoint)
    }
}

/// A change to the answers of the sim. Injections stay until
/// [`Sim::clear`].
#[derive(Debug, Clone, PartialEq)]
pub enum Injection {
    /// Cancels a journey, by the `ref` of its `JourneyDetailRef`: its
    /// departures, arrivals and legs, and its stops. Realtime times go.
    Cancel { journey: String },
    /// Delays a journey: its realtime times become the scheduled ones plus
    /// `minutes`.
    Delay { journey: String, minutes: i64 },
    /// Removes the realtime data: times, tracks and prognoses.
    NoRealtime,
    /// Answers with another `serverVersion`.
    ServerVersion(String),
    /// Answers a service with another fixture of the version, like
    /// `departureBoard-cancellations.json`.
    Fixture { endpoint: Endpoint, name: String },
    /// Answers with an error.
    Fail(Failure),
    /// Waits this long before answering.
    Slow(Duration),
    /// Answers every request with a body that is not JSON.
    Malformed,
}

/// What a recorded request holds instead of a key that is not
/// [`ACCESS_ID`].
pub const REDACTED: &str = "[redacted]";

/// A request the sim received. A key other than [`ACCESS_ID`] is recorded
/// as [`REDACTED`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recorded {
    pub path: String,
    /// The query parameters, decoded, in the order sent.
    pub query: Vec<(String, String)>,
    pub user_agent: Option<String>,
}

impl Recorded {
    /// The value of a query parameter.
    pub fn param(&self, name: &str) -> Option<&str> {
        self.query
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

#[derive(Debug, Default)]
struct Inner {
    injections: Vec<Injection>,
    requests: Vec<Recorded>,
}

type Shared = Arc<Mutex<Inner>>;

fn lock(shared: &Shared) -> MutexGuard<'_, Inner> {
    shared
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A running sim. It stops when dropped.
#[derive(Debug)]
pub struct Sim {
    address: std::net::SocketAddr,
    shared: Shared,
    task: JoinHandle<std::io::Result<()>>,
}

impl Sim {
    /// Starts a sim on a free port of 127.0.0.1, on the current Tokio runtime.
    ///
    /// # Panics
    ///
    /// If no loopback port can be bound.
    pub async fn start() -> Self {
        Self::start_at(0).await
    }

    /// Starts a sim on `port` of 127.0.0.1, a free one for 0.
    ///
    /// # Panics
    ///
    /// If the port cannot be bound.
    pub async fn start_at(port: u16) -> Self {
        let shared = Shared::default();
        let app = Router::new()
            .fallback(handle)
            .with_state(Arc::clone(&shared));
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", port))
            .await
            .expect("the loopback port is free");
        let address = listener.local_addr().expect("the listener has an address");
        let task = tokio::spawn(axum::serve(listener, app).into_future());
        Self {
            address,
            shared,
            task,
        }
    }

    /// The base URL of version 2.39.
    pub fn base_url(&self) -> String {
        format!("http://{}/hapi/", self.address)
    }

    /// The base URL of version 2.52.
    pub fn latest_url(&self) -> String {
        format!("http://{}/hapi/latest/", self.address)
    }

    pub fn inject(&self, injection: Injection) {
        lock(&self.shared).injections.push(injection);
    }

    /// Removes all injections.
    pub fn clear(&self) {
        lock(&self.shared).injections.clear();
    }

    /// The requests received so far.
    pub fn requests(&self) -> Vec<Recorded> {
        lock(&self.shared).requests.clone()
    }
}

impl Drop for Sim {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// The version and the service of a path.
fn route(path: &str) -> Option<(Version, Endpoint)> {
    let rest = path.strip_prefix("/hapi/")?;
    let (version, service) = match rest.strip_prefix("latest/") {
        Some(service) => (Version::V2_52, service),
        None => (Version::V2_39, rest),
    };
    let endpoint = Endpoint::ALL
        .into_iter()
        .find(|endpoint| endpoint.service() == service)?;
    Some((version, endpoint))
}

async fn handle(State(shared): State<Shared>, request: Request) -> Response {
    let uri = request.uri();
    let recorded = Recorded {
        path: uri.path().to_owned(),
        query: form_urlencoded::parse(uri.query().unwrap_or_default().as_bytes())
            .into_owned()
            .map(|(name, value)| {
                // Any key but the one of the sim may be a real one: it must
                // not end up in a recording, which tests print.
                let value = if name == "accessId" && !value.is_empty() && value != ACCESS_ID {
                    REDACTED.to_owned()
                } else {
                    value
                };
                (name, value)
            })
            .collect(),
        user_agent: request
            .headers()
            .get(header::USER_AGENT)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned),
    };
    let route = route(&recorded.path);
    let (injections, failure) = {
        let mut inner = lock(&shared);
        inner.requests.push(recorded.clone());
        let failure = route.and_then(|(_, endpoint)| take_failure(&mut inner, endpoint));
        (inner.injections.clone(), failure)
    };
    for injection in &injections {
        if let Injection::Slow(delay) = injection {
            tokio::time::sleep(*delay).await;
        }
    }
    let Some((version, endpoint)) = route else {
        return text(StatusCode::NOT_FOUND, "Not Found");
    };
    if let Some(response) = check_key(version, &recorded) {
        return response;
    }
    if let Some(failure) = failure {
        return fail(version, &failure);
    }
    answer(version, endpoint, &recorded, &injections)
}

/// The first failure for `endpoint`, counted down.
fn take_failure(inner: &mut Inner, endpoint: Endpoint) -> Option<Failure> {
    inner
        .injections
        .iter_mut()
        .find_map(|injection| match injection {
            Injection::Fail(failure) if failure.applies_to(endpoint) => {
                if let Some(times) = &mut failure.times {
                    *times -= 1;
                }
                Some(failure.clone())
            }
            _ => None,
        })
}

/// The answer of the RMV server to a missing or a wrong key.
fn check_key(version: Version, request: &Recorded) -> Option<Response> {
    let key = request.param("accessId").unwrap_or_default();
    if key.is_empty() {
        let body = fixture(version, "errors/nokey.xml").expect("the fixture exists");
        return Some(xml(StatusCode::BAD_REQUEST, body.to_owned()));
    }
    if key == ACCESS_ID {
        return None;
    }
    Some(if request.param("format") == Some("json") {
        let body = fixture(version, "errors/auth.json").expect("the fixture exists");
        json(StatusCode::UNAUTHORIZED, body.to_owned())
    } else {
        let body = fixture(version, "errors/auth.xml").expect("the fixture exists");
        xml(StatusCode::UNAUTHORIZED, body.to_owned())
    })
}

fn fail(version: Version, failure: &Failure) -> Response {
    let status = StatusCode::from_u16(failure.status).expect("a valid status code");
    let mut response = match &failure.code {
        None => text(status, status.canonical_reason().unwrap_or("error")),
        Some(code) if failure.xml => xml(status, error_xml(version, code)),
        Some(code) => json(status, error_json(version, code)),
    };
    if let Some(seconds) = failure.retry_after_seconds {
        response
            .headers_mut()
            .insert(header::RETRY_AFTER, HeaderValue::from(seconds));
    }
    response
}

fn server_version(version: Version) -> &'static str {
    match version {
        Version::V2_39 => "2.39.1",
        Version::V2_52 => "2.52.0",
    }
}

fn error_json(version: Version, code: &str) -> String {
    serde_json::json!({
        "serverVersion": server_version(version),
        "dialectVersion": version.as_str(),
        "errorCode": code,
        "errorText": format!("sim error {code}"),
        "requestId": "sim",
    })
    .to_string()
}

fn error_xml(version: Version, code: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Error serverVersion="{}" dialectVersion="{}" errorCode="{code}" errorText="sim error {code}" requestId="sim" xmlns="http://hacon.de/hafas/proxy/hafas-proxy"/>"#,
        server_version(version),
        version.as_str(),
    )
}

/// The fixture of a service: an injected one, the one of the journey for
/// `journeyDetail`, or the default one.
fn fixture_name(
    version: Version,
    endpoint: Endpoint,
    request: &Recorded,
    injections: &[Injection],
) -> String {
    let injected = injections
        .iter()
        .rev()
        .find_map(|injection| match injection {
            Injection::Fixture {
                endpoint: target,
                name,
            } if *target == endpoint => Some(name.clone()),
            _ => None,
        });
    if let Some(name) = injected {
        return name;
    }
    if endpoint == Endpoint::JourneyDetail
        && version == Version::V2_39
        && request.param("id") == Some(CANCELLED_JOURNEY)
    {
        return "journeyDetail-cancelled.json".to_owned();
    }
    format!("{}.json", endpoint.service())
}

fn answer(
    version: Version,
    endpoint: Endpoint,
    request: &Recorded,
    injections: &[Injection],
) -> Response {
    if injections.contains(&Injection::Malformed) {
        return json(StatusCode::OK, "<html>".to_owned());
    }
    let name = fixture_name(version, endpoint, request, injections);
    let body = fixture(version, &name).unwrap_or_else(|| panic!("no fixture {name}"));
    let mut body: Value = serde_json::from_str(body).expect("the fixtures are valid JSON");
    for injection in injections {
        modify(&mut body, injection);
    }
    json(StatusCode::OK, body.to_string())
}

fn json(status: StatusCode, body: String) -> Response {
    let kind = "application/json; charset=utf-8";
    (status, [(header::CONTENT_TYPE, kind)], body).into_response()
}

fn xml(status: StatusCode, body: String) -> Response {
    let kind = "application/xml; charset=utf-8";
    (status, [(header::CONTENT_TYPE, kind)], body).into_response()
}

fn text(status: StatusCode, body: &'static str) -> Response {
    let kind = "text/plain; charset=utf-8";
    (status, [(header::CONTENT_TYPE, kind)], body).into_response()
}

/// Applies an injection that changes the data.
fn modify(body: &mut Value, injection: &Injection) {
    match injection {
        Injection::Cancel { journey } => {
            for_journey(body, journey, &mut |item| cancel(item, journey));
        }
        Injection::Delay { journey, minutes } => {
            for_journey(body, journey, &mut |item| delay(item, journey, *minutes));
        }
        Injection::NoRealtime => no_realtime(body),
        Injection::ServerVersion(server) => body["serverVersion"] = server.as_str().into(),
        _ => {}
    }
}

/// Calls `f` with every object of the journey: departures, arrivals and legs
/// with its `JourneyDetailRef`, and a journey detail with its `ref`.
fn for_journey(value: &mut Value, journey: &str, f: &mut impl FnMut(&mut Value)) {
    match value {
        Value::Object(map) => {
            let reference = map
                .get("JourneyDetailRef")
                .and_then(|reference| reference.get("ref"))
                .or_else(|| map.get("ref"));
            if reference.and_then(Value::as_str) == Some(journey) {
                f(value);
                return;
            }
            for child in map.values_mut() {
                for_journey(child, journey, f);
            }
        }
        Value::Array(items) => {
            for item in items {
                for_journey(item, journey, f);
            }
        }
        _ => {}
    }
}

/// Calls `f` with every object below `value`, `value` included. With a
/// `journey`, objects of another journey (with another `JourneyDetailRef`,
/// like the alternatives of `Freq`) are left out, with all below them.
fn for_each_object(
    value: &mut Value,
    journey: Option<&str>,
    f: &mut impl FnMut(&mut serde_json::Map<String, Value>),
) {
    match value {
        Value::Object(map) => {
            let other = map
                .get("JourneyDetailRef")
                .and_then(|reference| reference.get("ref"))
                .and_then(Value::as_str)
                .zip(journey)
                .is_some_and(|(reference, journey)| reference != journey);
            if other {
                return;
            }
            f(map);
            for child in map.values_mut() {
                for_each_object(child, journey, f);
            }
        }
        Value::Array(items) => {
            for item in items {
                for_each_object(item, journey, f);
            }
        }
        _ => {}
    }
}

/// The scheduled time fields and their realtime ones: of a board event or
/// an end of a leg, and of the departure and the arrival at a stop.
const TIMES: [(&str, &str, &str, &str); 3] = [
    ("time", "date", "rtTime", "rtDate"),
    ("depTime", "depDate", "rtDepTime", "rtDepDate"),
    ("arrTime", "arrDate", "rtArrTime", "rtArrDate"),
];

/// Whether a key holds realtime data.
fn is_realtime(key: &str) -> bool {
    let realtime = key
        .strip_prefix("rt")
        .is_some_and(|rest| rest.starts_with(char::is_uppercase));
    realtime || key.ends_with("rognosisType") || key == "planRtTs"
}

fn cancel(item: &mut Value, journey: &str) {
    item["cancelled"] = Value::Bool(true);
    for_each_object(item, Some(journey), &mut |map| {
        map.retain(|key, _| !is_realtime(key));
        if map.contains_key("depTime") {
            map.insert("cancelledDeparture".to_owned(), Value::Bool(true));
        }
        if map.contains_key("arrTime") {
            map.insert("cancelledArrival".to_owned(), Value::Bool(true));
        }
    });
}

fn delay(item: &mut Value, journey: &str, minutes: i64) {
    for_each_object(item, Some(journey), &mut |map| {
        for (time, date, rt_time, rt_date) in TIMES {
            let (Some(Value::String(t)), Some(Value::String(d))) = (map.get(time), map.get(date))
            else {
                continue;
            };
            let scheduled: DateTime = format!("{d}T{t}").parse().expect("the fixture times parse");
            let shifted = scheduled + SignedDuration::from_mins(minutes);
            let (t, d) = (shifted.time().to_string(), shifted.date().to_string());
            map.insert(rt_time.to_owned(), t.into());
            map.insert(rt_date.to_owned(), d.into());
        }
    });
}

fn no_realtime(body: &mut Value) {
    for_each_object(body, None, &mut |map| {
        map.retain(|key, _| !is_realtime(key));
    });
}
