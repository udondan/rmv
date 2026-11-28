//! The operations against the fake server, with the responses of both
//! dialect versions.

use std::sync::Arc;
use std::time::Duration;

use hafas_sim::{
    ACCESS_ID, DEPARTURE_JOURNEY, Endpoint, Failure, Injection, Recorded, Sim, Version, fixture,
};
use jiff::Timestamp;
use rmv_core::{
    Config, DeparturesQuery, Error, MAX_CONNECTIONS, MAX_STOPS, Realtime, Rmv, Settings, Status,
    StopsQuery, TripQuery,
};

/// Before the departures of both fixture sets, on the day they were taken.
const NOW: &str = "2026-11-28T07:00:00Z";

fn config(base_url: &str, retries: u32) -> Config {
    let settings = Settings {
        access_id: Some(ACCESS_ID.to_owned()),
        base_url: Some(base_url.to_owned()),
        timeout_seconds: Some(5),
        retries: Some(retries),
        delay_threshold_minutes: None,
    };
    Config::new(settings, &|_| None)
}

fn rmv(base_url: &str) -> Rmv {
    Rmv::new(&config(base_url, 2), "rmv-test/0")
        .unwrap()
        .with_retry_delay(Duration::from_millis(1))
        .with_clock(Arc::new(|| NOW.parse().unwrap()))
}

/// Both versions of the sim, each with its client.
async fn both() -> [(Sim, Rmv); 2] {
    let old = Sim::start().await;
    let new = Sim::start().await;
    let old_rmv = rmv(&old.base_url());
    let new_rmv = rmv(&new.latest_url());
    [(old, old_rmv), (new, new_rmv)]
}

fn requests_to(sim: &Sim, service: &str) -> Vec<Recorded> {
    sim.requests()
        .into_iter()
        .filter(|request| request.path.ends_with(service))
        .collect()
}

#[tokio::test]
async fn needs_an_access_key() {
    let empty = Config::new(Settings::default(), &|_| None);
    let error = Rmv::new(&empty, "rmv-test/0").unwrap_err();
    assert_eq!(error.status(), "access_id_missing");
    let mut broken = config("http://127.0.0.1:1/hapi/", 0);
    broken.base_url = "not a url".to_owned();
    assert_eq!(
        Rmv::new(&broken, "rmv-test/0").unwrap_err().status(),
        "config_error"
    );
}

#[tokio::test]
async fn shows_no_key_in_debug() {
    let sim = Sim::start().await;
    let rmv = rmv(&sim.base_url());
    assert!(!format!("{rmv:?}").contains(ACCESS_ID), "{rmv:?}");
}

#[tokio::test]
async fn finds_stops() {
    for (sim, rmv) in both().await {
        let result = rmv
            .find_stops(&StopsQuery {
                text: " Hauptwache ".to_owned(),
                near: Some((50.11, 8.68)),
                count: 99,
            })
            .await
            .unwrap();
        assert_eq!(result.query, " Hauptwache ");
        let first = &result.stops[0];
        assert_eq!(first.id, "3000001");
        assert_eq!(first.name, "Frankfurt (Main) Hauptwache");
        assert_ne!(first.modes, [] as [std::string::String; 0]);
        let request = &requests_to(&sim, "location.name")[0];
        assert_eq!(request.param("input"), Some("Hauptwache"));
        assert_eq!(request.param("type"), Some("S"));
        assert_eq!(request.param("maxNo"), Some(MAX_STOPS.to_string().as_str()));
        assert_eq!(request.param("coordLat"), Some("50.11"));
        assert!(
            request
                .user_agent
                .as_deref()
                .unwrap()
                .starts_with("rmv-test/0 (+https://")
        );
    }
}

#[tokio::test]
async fn nothing_found_is_an_empty_list() {
    let sim = Sim::start().await;
    sim.inject(Injection::Fail(Failure::api(400, "SVC_NO_MATCH")));
    let rmv = rmv(&sim.base_url());
    let query = StopsQuery {
        text: "Nirgendwo".to_owned(),
        ..StopsQuery::default()
    };
    assert_eq!(
        rmv.find_stops(&query).await.unwrap().stops,
        [] as [rmv_core::model::StopMatch; 0]
    );
    assert_eq!(
        requests_to(&sim, "location.name")[0].param("maxNo"),
        Some("1")
    );
    let error = rmv.resolve_stop("Nirgendwo").await.unwrap_err();
    assert_eq!(error.status(), "stop_not_found");
}

#[tokio::test]
async fn resolves_stops() {
    let [(old, old_rmv), (new, new_rmv)] = both().await;
    // An ID needs no request.
    assert_eq!(
        old_rmv.resolve_stop(" 3000010 ").await.unwrap(),
        ("3000010".to_owned(), None)
    );
    let error = old_rmv.resolve_stop("  ").await.unwrap_err();
    assert_eq!(error.status(), "stop_not_found");
    assert_eq!(old.requests(), [] as [hafas_sim::Recorded; 0]);

    let (id, name) = old_rmv.resolve_stop("Hauptwache").await.unwrap();
    assert_eq!(id, "3000001");
    assert_eq!(name.as_deref(), Some("Frankfurt (Main) Hauptwache"));
    // 2.52 finds two stops with every word.
    let error = new_rmv.resolve_stop("Hauptwache").await.unwrap_err();
    assert_eq!(error.status(), "ambiguous_stop");
    assert_eq!(error.body().candidates.len(), 2);
    let (id, _) = new_rmv
        .resolve_stop("frankfurt main hauptwache")
        .await
        .unwrap();
    assert_eq!(id, "3000001");
    assert_eq!(requests_to(&new, "location.name").len(), 2);
}

#[tokio::test]
async fn lists_departures() {
    for (sim, rmv) in both().await {
        let result = rmv
            .departures(&DeparturesQuery {
                stop: "3000010".to_owned(),
                time: Some("2026-11-28T07:40:00Z".parse().unwrap()),
                count: 500,
                modes: vec!["suburban".to_owned(), "BUS".to_owned()],
                ..DeparturesQuery::default()
            })
            .await
            .unwrap();
        assert!(!result.arrivals);
        assert_eq!(result.departures.len(), 3);
        assert!(
            result
                .stop
                .name
                .starts_with("Frankfurt (Main) Hauptbahnhof")
        );
        assert!(result.departures.iter().all(|d| d.headsign.is_some()));
        assert!(result.realtime_as_of.is_some());
        let later: Timestamp = result
            .page_cursor
            .later
            .as_deref()
            .unwrap()
            .parse()
            .unwrap();
        let last: Timestamp = result.departures[2].stop.time.scheduled.parse().unwrap();
        assert_eq!(later.as_second() - last.as_second(), 60);
        assert_eq!(result.page_cursor.earlier, None);
        let request = &requests_to(&sim, "departureBoard")[0];
        assert_eq!(request.param("id"), Some("3000010"));
        assert_eq!(request.param("date"), Some("2026-11-28"));
        assert_eq!(request.param("time"), Some("08:40"));
        assert_eq!(request.param("maxJourneys"), Some("100"));
        assert_eq!(request.param("products"), Some("200"));
        assert_eq!(request.param("duration"), Some("1439"));
    }
}

#[tokio::test]
async fn lists_arrivals() {
    for (sim, rmv) in both().await {
        let result = rmv
            .departures(&DeparturesQuery {
                stop: "3000010".to_owned(),
                arrivals: true,
                page_cursor: Some("2026-11-28T08:00:00+01:00".to_owned()),
                ..DeparturesQuery::default()
            })
            .await
            .unwrap();
        assert!(result.arrivals);
        assert_eq!(result.departures.len(), 3);
        assert!(result.departures.iter().all(|d| d.headsign.is_none()));
        assert!(result.departures.iter().any(|d| d.origin.is_some()));
        let request = &requests_to(&sim, "arrivalBoard")[0];
        assert_eq!(request.param("time"), Some("08:00"));
        assert_eq!(request.param("maxJourneys"), Some("1"));
        assert_eq!(request.param("products"), None);
    }
}

#[tokio::test]
async fn an_empty_board_keeps_the_stop() {
    let sim = Sim::start().await;
    sim.inject(Injection::Fail(Failure::api(400, "SVC_NO_RESULT")));
    let rmv = rmv(&sim.base_url());
    for arrivals in [false, true] {
        let result = rmv
            .departures(&DeparturesQuery {
                stop: "3000010".to_owned(),
                arrivals,
                ..DeparturesQuery::default()
            })
            .await
            .unwrap();
        assert_eq!(result.departures, [] as [rmv_core::model::Departure; 0]);
        assert_eq!(result.stop.id.as_deref(), Some("3000010"));
        assert_eq!(result.page_cursor.later, None);
    }
}

#[tokio::test]
async fn checks_departure_queries_before_any_request() {
    let sim = Sim::start().await;
    let rmv = rmv(&sim.base_url());
    for query in [
        DeparturesQuery {
            stop: "3000010".to_owned(),
            modes: vec!["FERRY".to_owned()],
            ..DeparturesQuery::default()
        },
        DeparturesQuery {
            stop: "3000010".to_owned(),
            page_cursor: Some("tomorrow".to_owned()),
            ..DeparturesQuery::default()
        },
    ] {
        let error = rmv.departures(&query).await.unwrap_err();
        assert_eq!(error.status(), "bad_request");
    }
    assert_eq!(sim.requests(), [] as [hafas_sim::Recorded; 0]);
}

#[tokio::test]
async fn shows_a_cancelled_departure() {
    let sim = Sim::start().await;
    sim.inject(Injection::Cancel {
        journey: DEPARTURE_JOURNEY.to_owned(),
    });
    let rmv = rmv(&sim.base_url());
    let result = rmv
        .departures(&DeparturesQuery {
            stop: "3000010".to_owned(),
            ..DeparturesQuery::default()
        })
        .await
        .unwrap();
    assert!(result.departures[0].cancelled);
    assert!(result.departures[1..].iter().all(|d| !d.cancelled));
}

#[tokio::test]
async fn finds_connections() {
    for (sim, rmv) in both().await {
        let result = rmv
            .trip(&TripQuery {
                from: "3000010".to_owned(),
                to: "50.11,8.68".to_owned(),
                count: 50,
                max_transfers: Some(2),
                modes: vec!["RAIL".to_owned()],
                ..TripQuery::default()
            })
            .await
            .unwrap();
        assert_eq!(result.connections.len(), 2);
        assert!(
            result
                .from
                .name
                .starts_with("Frankfurt (Main) Hauptbahnhof")
        );
        assert!(
            result.connections[0].departure.scheduled <= result.connections[1].departure.scheduled
        );
        assert!(result.connections.iter().all(|c| c.recheck_token.is_some()));
        assert!(result.page_cursor.earlier.is_some());
        assert!(result.page_cursor.later.is_some());
        assert!(result.realtime_as_of.is_some());
        let request = &requests_to(&sim, "trip")[0];
        assert_eq!(
            request.param("originExtId").or(request.param("originId")),
            Some("3000010")
        );
        assert_eq!(request.param("destCoordLat"), Some("50.11"));
        assert_eq!(
            request.param("numF"),
            Some(MAX_CONNECTIONS.to_string().as_str())
        );
        assert_eq!(request.param("numB"), None);
        assert_eq!(request.param("maxChange"), Some("2"));
        assert_eq!(request.param("products"), Some("15"));
        assert_eq!(request.param("rtMode"), Some("INFOS"));
        assert_eq!(request.param("searchForArrival"), None);
    }
}

#[tokio::test]
async fn arriving_by_a_time_fills_up_with_an_earlier_page() {
    let sim = Sim::start().await;
    let rmv = rmv(&sim.base_url());
    let result = rmv
        .trip(&TripQuery {
            from: "3000010".to_owned(),
            to: "3000001".to_owned(),
            time: Some("2026-11-28T08:00:00Z".parse().unwrap()),
            arrive_by: true,
            count: 4,
            realtime_routing: true,
            ..TripQuery::default()
        })
        .await
        .unwrap();
    // The sim answers the same page again: the connections count once.
    assert_eq!(result.connections.len(), 2);
    let requests = requests_to(&sim, "trip");
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].param("searchForArrival"), Some("1"));
    assert_eq!(requests[0].param("time"), Some("09:00"));
    assert_eq!(requests[0].param("rtMode"), Some("REALTIME"));
    assert!(requests[1].param("context").is_some());

    // With a cursor, there is one request and no time.
    let cursor = result.page_cursor.earlier.unwrap();
    rmv.trip(&TripQuery {
        from: "3000010".to_owned(),
        to: "3000001".to_owned(),
        arrive_by: true,
        count: 4,
        page_cursor: Some(cursor.clone()),
        time: Some(Timestamp::UNIX_EPOCH),
        ..TripQuery::default()
    })
    .await
    .unwrap();
    let requests = requests_to(&sim, "trip");
    assert_eq!(requests.len(), 3);
    assert_eq!(requests[2].param("context"), Some(cursor.as_str()));
    assert_eq!(requests[2].param("time"), None);
}

#[tokio::test]
async fn checks_trip_queries_before_any_request() {
    let sim = Sim::start().await;
    let rmv = rmv(&sim.base_url());
    for query in [
        TripQuery {
            from: "1".to_owned(),
            to: "2".to_owned(),
            max_transfers: Some(12),
            ..TripQuery::default()
        },
        TripQuery {
            from: "1".to_owned(),
            to: "2".to_owned(),
            modes: vec!["FERRY".to_owned()],
            ..TripQuery::default()
        },
    ] {
        assert_eq!(rmv.trip(&query).await.unwrap_err().status(), "bad_request");
    }
    let error = rmv.recheck(" ").await.unwrap_err();
    assert_eq!(error.status(), "bad_request");
    assert_eq!(sim.requests(), [] as [hafas_sim::Recorded; 0]);
}

#[tokio::test]
async fn no_connection_is_an_empty_list() {
    let sim = Sim::start().await;
    sim.inject(Injection::Fail(
        Failure::api(400, "SVC_NO_RESULT").on(Endpoint::Trip),
    ));
    let rmv = rmv(&sim.base_url());
    let result = rmv
        .trip(&TripQuery {
            from: "Hauptwache".to_owned(),
            to: "3000010".to_owned(),
            ..TripQuery::default()
        })
        .await
        .unwrap();
    assert_eq!(result.connections, [] as [rmv_core::model::Connection; 0]);
    assert_eq!(result.from.name, "Frankfurt (Main) Hauptwache");
    assert_eq!(result.from.id.as_deref(), Some("3000001"));
    assert_eq!(result.to.name, "3000010");
}

/// The `ref` of the first leg of the trip fixture of 2.39.
fn first_leg() -> String {
    let body = fixture(Version::V2_39, "trip.json").unwrap();
    let value: serde_json::Value = serde_json::from_str(body).unwrap();
    value["Trip"][0]["LegList"]["Leg"][0]["JourneyDetailRef"]["ref"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn simple_trip() -> TripQuery {
    TripQuery {
        from: "3000010".to_owned(),
        to: "3000001".to_owned(),
        ..TripQuery::default()
    }
}

#[tokio::test]
async fn a_cancelled_ride_cancels_the_connection() {
    let sim = Sim::start().await;
    sim.inject(Injection::Cancel {
        journey: first_leg(),
    });
    let result = rmv(&sim.base_url()).trip(&simple_trip()).await.unwrap();
    let connection = &result.connections[0];
    assert_eq!(connection.status, Status::Cancelled);
    assert!(connection.legs[0].cancelled);
}

#[tokio::test]
async fn a_delayed_ride_delays_the_connection() {
    let sim = Sim::start().await;
    sim.inject(Injection::Delay {
        journey: first_leg(),
        minutes: 12,
    });
    let result = rmv(&sim.base_url()).trip(&simple_trip()).await.unwrap();
    let connection = &result.connections[0];
    assert_eq!(connection.status, Status::Delayed);
    assert_eq!(connection.max_delay_minutes, Some(12));
    assert_eq!(connection.arrival.delay_minutes, Some(12));
}

#[tokio::test]
async fn without_realtime_data_the_status_is_unknown() {
    let sim = Sim::start().await;
    sim.inject(Injection::NoRealtime);
    let result = rmv(&sim.base_url()).trip(&simple_trip()).await.unwrap();
    let connection = &result.connections[0];
    assert_eq!(connection.realtime, Realtime::None);
    assert_eq!(connection.arrival.delay_minutes, None);
}

#[tokio::test]
async fn shows_a_journey() {
    for (sim, rmv) in both().await {
        let result = rmv
            .journey(&format!(" {DEPARTURE_JOURNEY} "))
            .await
            .unwrap();
        assert_eq!(result.trip_id, DEPARTURE_JOURNEY);
        assert_eq!(result.stops.len(), 3);
        assert!(result.headsign.is_some());
        assert!(result.realtime_as_of.is_some());
        let request = &requests_to(&sim, "journeyDetail")[0];
        assert_eq!(request.param("id"), Some(DEPARTURE_JOURNEY));
    }
}

#[tokio::test]
async fn an_unknown_journey_is_not_found() {
    let sim = Sim::start().await;
    sim.inject(Injection::Fail(Failure::api(400, "SVC_NO_RESULT")));
    let error = rmv(&sim.base_url()).journey("x").await.unwrap_err();
    assert_eq!(error.status(), "not_found");
}

#[tokio::test]
async fn rechecks_a_connection() {
    for (sim, rmv) in both().await {
        let result = rmv.recheck(" token ").await.unwrap();
        assert_eq!(result.connections.len(), 1);
        assert_ne!(result.from.name, "");
        let request = &requests_to(&sim, "recon")[0];
        assert_eq!(request.param("ctx"), Some("token"));
        assert_eq!(request.param("rtMode"), Some("INFOS"));
    }
}

#[tokio::test]
async fn repeats_after_a_transient_error() {
    let sim = Sim::start().await;
    sim.inject(Injection::Fail(Failure::status(503).times(2)));
    let rmv = rmv(&sim.base_url());
    rmv.journey(DEPARTURE_JOURNEY).await.unwrap();
    assert_eq!(requests_to(&sim, "journeyDetail").len(), 3);

    sim.clear();
    sim.inject(Injection::Fail(Failure::status(502)));
    let error = rmv.journey(DEPARTURE_JOURNEY).await.unwrap_err();
    assert_eq!(error.status(), "unavailable");
    assert_eq!(requests_to(&sim, "journeyDetail").len(), 6);
}

#[tokio::test]
async fn never_repeats_a_rejection() {
    let sim = Sim::start().await;
    let rmv = rmv(&sim.base_url());
    for (failure, status) in [
        (Failure::quota(), "rate_limited"),
        (Failure::too_many_requests().retry_after(1), "rate_limited"),
        (Failure::status(400), "bad_request"),
        (Failure::api(403, "API_AUTH").xml(), "access_denied"),
    ] {
        sim.clear();
        let before = sim.requests().len();
        sim.inject(Injection::Fail(failure));
        let error = rmv.journey(DEPARTURE_JOURNEY).await.unwrap_err();
        assert_eq!(error.status(), status, "{error}");
        assert_eq!(sim.requests().len(), before + 1);
    }
}

#[tokio::test]
async fn a_wrong_key_is_denied() {
    let sim = Sim::start().await;
    let mut config = config(&sim.base_url(), 2);
    config.access_id = Some("wrong-secret-key".to_owned());
    let rmv = Rmv::new(&config, "rmv-test/0").unwrap();
    let error = rmv.journey(DEPARTURE_JOURNEY).await.unwrap_err();
    assert_eq!(error.status(), "access_denied");
    let text = format!(
        "{error} {error:?} {}",
        serde_json::to_string(&error.body()).unwrap()
    );
    assert!(!text.contains("wrong-secret-key"), "{text}");
    assert_eq!(sim.requests().len(), 1);
}

#[tokio::test]
async fn gives_up_when_the_time_is_over() {
    let sim = Sim::start().await;
    sim.inject(Injection::Slow(Duration::from_secs(3)));
    let mut settings = Settings {
        access_id: Some(ACCESS_ID.to_owned()),
        base_url: Some(sim.base_url()),
        ..Settings::default()
    };
    settings.set("timeout_seconds", Some("1")).unwrap();
    let rmv = Rmv::new(&Config::new(settings, &|_| None), "rmv-test/0")
        .unwrap()
        .with_retry_delay(Duration::from_millis(1));
    let started = std::time::Instant::now();
    let error = rmv.journey(DEPARTURE_JOURNEY).await.unwrap_err();
    assert_eq!(error.status(), "timeout");
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
}

#[tokio::test]
async fn a_malformed_answer_is_an_upstream_error() {
    let sim = Sim::start().await;
    sim.inject(Injection::Malformed);
    let error = rmv(&sim.base_url())
        .journey(DEPARTURE_JOURNEY)
        .await
        .unwrap_err();
    assert_eq!(error.status(), "upstream_error");
    assert!(!error.to_string().contains(ACCESS_ID), "{error}");
}

#[tokio::test]
async fn an_unreachable_server_is_unavailable() {
    // A port nobody listens on: bind one and close it again.
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let rmv = Rmv::new(
        &config(&format!("http://127.0.0.1:{port}/hapi/"), 1),
        "rmv-test/0",
    )
    .unwrap()
    .with_retry_delay(Duration::from_millis(1));
    let error: Error = rmv.journey(DEPARTURE_JOURNEY).await.unwrap_err();
    assert_eq!(error.status(), "unavailable");
    assert!(
        !format!("{error} {error:?}").contains(ACCESS_ID),
        "{error:?}"
    );
}

#[tokio::test]
async fn a_used_up_quota_fails_the_board() {
    let sim = Sim::start().await;
    sim.inject(Injection::Fail(
        Failure::quota().on(Endpoint::DepartureBoard),
    ));
    let error = rmv(&sim.base_url())
        .departures(&DeparturesQuery {
            stop: "3000010".to_owned(),
            ..DeparturesQuery::default()
        })
        .await
        .unwrap_err();
    assert_eq!(error.status(), "rate_limited");
}

#[tokio::test]
async fn notes_a_newer_api_version() {
    for (sim, rmv) in both().await {
        let query = StopsQuery {
            text: "Frankfurt Hauptbahnhof".to_owned(),
            count: 1,
            ..StopsQuery::default()
        };
        rmv.find_stops(&query).await.unwrap();
        assert_eq!(rmv.newer_version(), None);
        sim.inject(Injection::ServerVersion("2.60.0".to_owned()));
        // Clones share what they noted.
        rmv.clone().find_stops(&query).await.unwrap();
        assert_eq!(rmv.newer_version(), Some("2.60"));
    }
}
