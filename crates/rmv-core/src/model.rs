//! The output: the same types for JSON, YAML and the structured content of
//! the MCP tools. Times are RFC 3339 with the offset of `Europe/Berlin`,
//! like `2026-11-28T08:44:00+01:00`. Delays are whole minutes, late
//! positive, early negative.
//!
//! Texts from the API (stop names, alert texts) are data: they may contain
//! anything.

use jiff::Timestamp;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::status::{Realtime, Reason, Status};

/// Longest alert text, in bytes. Longer texts are cut.
pub const MAX_ALERT_TEXT: usize = 2048;

/// The data source and its terms. Keep it with the data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Attribution {
    pub text: String,
    /// The open data offer of RMV.
    pub sources_url: String,
    /// The terms of use of the API.
    pub usage_rules_url: String,
}

impl Default for Attribution {
    fn default() -> Self {
        Self {
            text: "Daten: Rhein-Main-Verkehrsverbund (RMV)".to_owned(),
            sources_url: "https://www.rmv.de/s/de/rmv-open-data".to_owned(),
            usage_rules_url: "https://www.rmv.de/s/de/rmv-open-data/nutzungsbedingung".to_owned(),
        }
    }
}

/// A stop, as found by name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StopMatch {
    /// The ID to pass instead of the name.
    pub id: String,
    pub name: String,
    /// The town or district, to tell stops of the same name apart.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub area: Option<String>,
    /// The global ID of the stop (DHID), like `de:06412:10`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dhid: Option<String>,
    pub lat: f64,
    pub lon: f64,
    /// The modes that serve the stop, like `SUBURBAN`.
    pub modes: Vec<String>,
}

/// The answer to a stop search.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct FindStopResult {
    pub query: String,
    pub stops: Vec<StopMatch>,
    pub attribution: Attribution,
    pub warnings: Vec<String>,
}

/// A stop of a connection or departure.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Location {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dhid: Option<String>,
}

/// A time by the schedule and the expected or actual one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Time {
    pub scheduled: String,
    /// The best known time: with realtime data the expected or actual one,
    /// else the schedule.
    pub actual: String,
    /// `actual` minus `scheduled`. Absent without realtime data.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delay_minutes: Option<i64>,
}

impl Time {
    pub(crate) fn new(scheduled: Timestamp, actual: Timestamp, realtime: bool) -> Self {
        Self {
            scheduled: crate::time::format(scheduled),
            actual: crate::time::format(actual),
            delay_minutes: realtime.then(|| delay_minutes(scheduled, actual)),
        }
    }
}

/// Where a leg starts or ends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct StopEvent {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dhid: Option<String>,
    #[serde(flatten)]
    pub time: Time,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scheduled_track: Option<String>,
    /// Whether boarding or alighting here is cancelled.
    pub cancelled: bool,
}

/// One leg of a connection: a ride or a walk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Leg {
    /// Like `SUBURBAN`, `BUS` or `WALK`.
    pub mode: String,
    /// The line, like `S2`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operator: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub headsign: Option<String>,
    /// For `rmv journey`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trip_id: Option<String>,
    pub from: StopEvent,
    pub to: StopEvent,
    pub duration_minutes: i64,
    /// Whether realtime data exists for this leg.
    pub realtime: bool,
    /// Whether the trip is cancelled.
    pub cancelled: bool,
    /// Whether passengers stay in the vehicle from the previous leg. RMV
    /// does not tell, so it is always false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stay_seated: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alerts: Vec<Alert>,
}

/// A connection with its status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Connection {
    /// What the caller has to know first; see the reasons.
    pub status: Status,
    /// Why the status is not `ok`, most important first.
    pub reasons: Vec<Reason>,
    /// Whether the rides have realtime data: all, some or none.
    pub realtime: Realtime,
    pub departure: Time,
    pub arrival: Time,
    pub duration_minutes: i64,
    pub transfers: i64,
    /// The largest delay of a ride, at departure or arrival.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_delay_minutes: Option<i64>,
    pub legs: Vec<Leg>,
    /// Messages about the whole connection, not about one of its legs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alerts: Vec<Alert>,
    /// For `rmv recheck`: the same connection with current data.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recheck_token: Option<String>,
}

/// Cursors for the next page, to pass as `page_cursor`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PageCursor {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub earlier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub later: Option<String>,
}

/// The answer to a connection search.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TripResult {
    pub from: Location,
    pub to: Location,
    /// Sorted by departure.
    pub connections: Vec<Connection>,
    pub page_cursor: PageCursor,
    /// When RMV last updated its realtime data.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub realtime_as_of: Option<String>,
    pub attribution: Attribution,
    pub warnings: Vec<String>,
}

/// A departure or arrival at a stop.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Departure {
    pub mode: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operator: Option<String>,
    /// Where the trip goes. Absent for arrivals, which have `origin`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub headsign: Option<String>,
    /// Where an arriving trip comes from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
    /// For `rmv journey`.
    pub trip_id: String,
    /// The stop or platform, with the time of the departure or arrival.
    pub stop: StopEvent,
    pub realtime: bool,
    /// Whether this departure or arrival is cancelled.
    pub cancelled: bool,
    /// Whether the whole trip is cancelled.
    pub trip_cancelled: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alerts: Vec<Alert>,
}

/// The departures or arrivals at a stop.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DeparturesResult {
    pub stop: Location,
    /// Whether these are arrivals instead of departures.
    pub arrivals: bool,
    pub departures: Vec<Departure>,
    pub page_cursor: PageCursor,
    /// When RMV last updated its realtime data.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub realtime_as_of: Option<String>,
    pub attribution: Attribution,
    pub warnings: Vec<String>,
}

/// A stop of a trip.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct JourneyStop {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dhid: Option<String>,
    /// Absent at the first stop.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arrival: Option<Time>,
    /// Absent at the last stop.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub departure: Option<Time>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scheduled_track: Option<String>,
    /// Whether the trip skips this stop.
    pub cancelled: bool,
}

/// One trip with all its stops.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct JourneyResult {
    pub trip_id: String,
    pub mode: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operator: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub headsign: Option<String>,
    pub realtime: bool,
    /// Whether the trip is cancelled.
    pub cancelled: bool,
    pub stops: Vec<JourneyStop>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alerts: Vec<Alert>,
    /// When RMV last updated its realtime data.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub realtime_as_of: Option<String>,
    pub attribution: Attribution,
    pub warnings: Vec<String>,
}

/// A service alert of RMV (HIM message).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Alert {
    pub header: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Not given by RMV.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effect: Option<String>,
    /// Not given by RMV.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub severity: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// When the alert applies.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub periods: Vec<Period>,
}

/// A period of an alert. An absent end means until further notice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Period {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<String>,
}

/// An error as output.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ErrorBody {
    pub error: String,
    /// Like `ambiguous_stop` or `rate_limited`.
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_after_seconds: Option<u64>,
    /// For `ambiguous_stop`: the stops to choose from.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<StopMatch>,
}

/// Seconds as whole minutes, rounded half away from zero.
pub(crate) fn minutes(seconds: i64) -> i64 {
    let sign = seconds.signum();
    sign * ((seconds.abs() + 30) / 60)
}

pub(crate) fn delay_minutes(scheduled: Timestamp, actual: Timestamp) -> i64 {
    minutes(actual.as_second() - scheduled.as_second())
}

/// The text without surrounding space, unless that leaves nothing.
pub(crate) fn non_empty(text: Option<&str>) -> Option<String> {
    text.map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

/// At most [`MAX_ALERT_TEXT`] bytes, cut at a character boundary.
pub(crate) fn truncate(text: &str) -> String {
    if text.len() <= MAX_ALERT_TEXT {
        return text.to_owned();
    }
    let mut end = MAX_ALERT_TEXT - '…'.len_utf8();
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &text[..end])
}

/// The DHID among the alternative IDs of a stop: `de:06412:10`, which 2.52
/// sends as `A×de:06412:10`.
pub(crate) fn dhid(alt_ids: &[String]) -> Option<String> {
    alt_ids
        .iter()
        .map(|id| id.trim().trim_start_matches("A×"))
        .find(|id| id.starts_with("de:"))
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_to_whole_minutes() {
        assert_eq!(minutes(0), 0);
        assert_eq!(minutes(29), 0);
        assert_eq!(minutes(30), 1);
        assert_eq!(minutes(-90), -2);
        assert_eq!(minutes(-89), -1);
        assert_eq!(minutes(600), 10);
    }

    #[test]
    fn cuts_long_texts() {
        assert_eq!(truncate("short"), "short");
        let long = "ä".repeat(MAX_ALERT_TEXT);
        let cut = truncate(&long);
        assert!(cut.len() <= MAX_ALERT_TEXT, "{}", cut.len());
        assert!(cut.ends_with('…'));
    }

    #[test]
    fn finds_the_dhid() {
        let ids = |ids: &[&str]| ids.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            dhid(&ids(&["3000010", "de:06412:10"])).as_deref(),
            Some("de:06412:10")
        );
        assert_eq!(
            dhid(&ids(&["A×de:06412:10"])).as_deref(),
            Some("de:06412:10")
        );
        assert_eq!(dhid(&ids(&["3000010"])), None);
        assert_eq!(dhid(&[]), None);
    }

    #[test]
    fn empty_texts_are_absent() {
        assert_eq!(non_empty(Some(" S2 ")).as_deref(), Some("S2"));
        assert_eq!(non_empty(Some("  ")), None);
        assert_eq!(non_empty(None), None);
    }

    #[test]
    fn names_rmv_as_the_source() {
        let attribution = Attribution::default();
        assert!(attribution.text.contains("RMV"), "{}", attribution.text);
        assert!(
            attribution
                .usage_rules_url
                .starts_with("https://www.rmv.de/")
        );
    }
}
