//! The status of a connection: whether the caller can still take it as
//! planned. Pure functions of the legs, the current time and the delay
//! threshold.
//!
//! Only rides count; walks and transfers have no realtime data and cannot
//! be cancelled.

use jiff::Timestamp;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::model::{delay_minutes, minutes};

/// What the caller has to know first, from most to least important.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// A ride, or boarding or alighting at a stop of it, is cancelled.
    Cancelled,
    /// A transfer cannot be made any more, or the first ride has left.
    Unreachable,
    /// The arrival is late by at least the threshold, or the departure is
    /// off by a minute or more.
    Delayed,
    /// No ride has realtime data: the times are the schedule.
    NoRealtime,
    /// As planned, as far as the realtime data tells.
    Ok,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cancelled => "cancelled",
            Self::Unreachable => "unreachable",
            Self::Delayed => "delayed",
            Self::NoRealtime => "no_realtime",
            Self::Ok => "ok",
        }
    }
}

/// How much of a connection has realtime data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Realtime {
    /// Every ride.
    Full,
    /// Some rides.
    Partial,
    /// No ride.
    None,
}

/// Where at a stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Departure,
    Arrival,
}

/// Why a connection has its status. `leg` is the index in `legs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Reason {
    /// The trip of the leg is cancelled.
    LegCancelled { leg: usize },
    /// Boarding (`departure`) or alighting (`arrival`) is not possible.
    StopCancelled { leg: usize, side: Side },
    /// The ride of `leg` cannot be reached from the previous one: it leaves
    /// before the previous ride arrives plus the walk in between (then
    /// `margin_minutes` is negative), or RMV reports the transfer as not
    /// possible (then it is the time left by the times).
    TransferMissed { leg: usize, margin_minutes: i64 },
    /// The first ride has left already.
    Departed { leg: usize, minutes_ago: i64 },
    /// The ride is late (positive) or early (negative).
    Delayed {
        leg: usize,
        side: Side,
        minutes: i64,
    },
    /// The ride has no realtime data.
    NoRealtime { leg: usize },
}

impl Reason {
    fn status(&self) -> Status {
        match self {
            Self::LegCancelled { .. } | Self::StopCancelled { .. } => Status::Cancelled,
            Self::TransferMissed { .. } | Self::Departed { .. } => Status::Unreachable,
            Self::Delayed { .. } => Status::Delayed,
            Self::NoRealtime { .. } => Status::NoRealtime,
        }
    }
}

/// The status of a connection with its reasons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Evaluation {
    pub status: Status,
    /// Most important first.
    pub reasons: Vec<Reason>,
    pub realtime: Realtime,
    pub max_delay_minutes: Option<i64>,
}

/// What the status needs to know of a leg.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "the signals of a leg are independent flags"
)]
pub(crate) struct Part {
    /// A ride, not a walk or transfer.
    pub transit: bool,
    pub scheduled_start: Timestamp,
    /// The best known departure.
    pub start: Timestamp,
    pub scheduled_end: Timestamp,
    /// The best known arrival.
    pub end: Timestamp,
    pub realtime: bool,
    /// The whole ride.
    pub cancelled: bool,
    /// Boarding at the start.
    pub from_cancelled: bool,
    /// Alighting at the end.
    pub to_cancelled: bool,
    /// RMV says the leg cannot be reached.
    pub unreachable: bool,
}

/// Evaluates a connection at `now`. Arrivals late by at least
/// `delay_threshold_minutes` count as delayed.
pub(crate) fn evaluate(parts: &[Part], now: Timestamp, delay_threshold_minutes: u32) -> Evaluation {
    let rides: Vec<(usize, &Part)> = parts
        .iter()
        .enumerate()
        .filter(|(_, part)| part.transit)
        .collect();
    let mut reasons = Vec::new();
    for &(index, part) in &rides {
        cancellations(index, part, &mut reasons);
    }
    transfers(parts, &rides, &mut reasons);
    if let Some(&(index, part)) = rides.first()
        && part.start < now
    {
        reasons.push(Reason::Departed {
            leg: index,
            minutes_ago: minutes(now.as_second() - part.start.as_second()),
        });
    }
    delays(&rides, delay_threshold_minutes, &mut reasons);
    for &(index, part) in &rides {
        if !part.realtime {
            reasons.push(Reason::NoRealtime { leg: index });
        }
    }

    let with_realtime = rides.iter().filter(|(_, part)| part.realtime).count();
    let realtime = if with_realtime == rides.len() {
        Realtime::Full
    } else if with_realtime == 0 {
        Realtime::None
    } else {
        Realtime::Partial
    };
    // Rides without realtime data make the status `no_realtime` only if no
    // ride has any.
    let status = reasons
        .iter()
        .map(Reason::status)
        .filter(|status| *status != Status::NoRealtime || realtime == Realtime::None)
        .min()
        .unwrap_or(Status::Ok);
    reasons.sort_by_key(Reason::status);
    let max_delay_minutes = rides
        .iter()
        .filter(|(_, part)| part.realtime)
        .flat_map(|(_, part)| {
            [
                delay_minutes(part.scheduled_start, part.start),
                delay_minutes(part.scheduled_end, part.end),
            ]
        })
        .max();
    Evaluation {
        status,
        reasons,
        realtime,
        max_delay_minutes,
    }
}

fn cancellations(index: usize, part: &Part, reasons: &mut Vec<Reason>) {
    if part.cancelled {
        reasons.push(Reason::LegCancelled { leg: index });
        return;
    }
    if part.from_cancelled {
        reasons.push(Reason::StopCancelled {
            leg: index,
            side: Side::Departure,
        });
    }
    if part.to_cancelled {
        reasons.push(Reason::StopCancelled {
            leg: index,
            side: Side::Arrival,
        });
    }
}

/// Transfers whose next ride leaves before the previous one arrives plus
/// the scheduled time of the walks in between, or that RMV reports as not
/// possible.
fn transfers(parts: &[Part], rides: &[(usize, &Part)], reasons: &mut Vec<Reason>) {
    for (&(previous_index, previous), &(index, next)) in rides.iter().zip(rides.iter().skip(1)) {
        let walk: i64 = parts[previous_index + 1..index]
            .iter()
            .map(|part| part.scheduled_end.as_second() - part.scheduled_start.as_second())
            .sum();
        let margin = next.start.as_second() - previous.end.as_second() - walk;
        if margin < 0 {
            reasons.push(Reason::TransferMissed {
                leg: index,
                margin_minutes: -minutes(-margin).max(1),
            });
        } else if next.unreachable && !next.cancelled {
            reasons.push(Reason::TransferMissed {
                leg: index,
                margin_minutes: minutes(margin),
            });
        }
    }
}

fn delays(rides: &[(usize, &Part)], threshold: u32, reasons: &mut Vec<Reason>) {
    if let Some(&(index, part)) = rides.first()
        && part.realtime
    {
        let minutes = delay_minutes(part.scheduled_start, part.start);
        if minutes != 0 {
            reasons.push(Reason::Delayed {
                leg: index,
                side: Side::Departure,
                minutes,
            });
        }
    }
    if let Some(&(index, part)) = rides.last()
        && part.realtime
    {
        let minutes = delay_minutes(part.scheduled_end, part.end);
        if minutes >= i64::from(threshold) && minutes > 0 {
            reasons.push(Reason::Delayed {
                leg: index,
                side: Side::Arrival,
                minutes,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(minute: i64) -> Timestamp {
        Timestamp::from_second(1_800_000_000 + minute * 60).unwrap()
    }

    /// A leg by the schedule from `start` to `end` (minutes), shifted by
    /// `delay` minutes.
    fn leg(transit: bool, start: i64, end: i64, delay: i64) -> Part {
        Part {
            transit,
            scheduled_start: at(start),
            scheduled_end: at(end),
            start: at(start + delay),
            end: at(end + delay),
            realtime: transit,
            ..Part::default()
        }
    }

    fn ride(start: i64, end: i64, delay: i64) -> Part {
        leg(true, start, end, delay)
    }

    fn walk(start: i64, end: i64, delay: i64) -> Part {
        leg(false, start, end, delay)
    }

    fn check(parts: &[Part]) -> Evaluation {
        evaluate(parts, at(-10), 2)
    }

    #[test]
    fn on_time_is_ok() {
        let result = check(&[walk(-2, 0, 0), ride(0, 5, 0), walk(5, 7, 0), ride(8, 12, 0)]);
        assert_eq!(result.status, Status::Ok);
        assert_eq!(result.reasons, []);
        assert_eq!(result.realtime, Realtime::Full);
        assert_eq!(result.max_delay_minutes, Some(0));
    }

    #[test]
    fn a_cancelled_trip_cancels_the_connection() {
        let cancelled = Part {
            cancelled: true,
            unreachable: true,
            ..ride(8, 12, 0)
        };
        let result = check(&[ride(0, 5, 0), cancelled]);
        assert_eq!(result.status, Status::Cancelled);
        assert_eq!(result.reasons, [Reason::LegCancelled { leg: 1 }]);
    }

    #[test]
    fn a_cancelled_stop_cancels_the_connection() {
        let skipped = Part {
            from_cancelled: true,
            to_cancelled: true,
            ..ride(0, 5, 0)
        };
        let result = check(&[skipped]);
        assert_eq!(result.status, Status::Cancelled);
        assert_eq!(
            result.reasons,
            [
                Reason::StopCancelled {
                    leg: 0,
                    side: Side::Departure
                },
                Reason::StopCancelled {
                    leg: 0,
                    side: Side::Arrival
                },
            ]
        );
    }

    #[test]
    fn walks_are_not_checked_for_cancellations() {
        let walk = Part {
            cancelled: true,
            to_cancelled: true,
            ..walk(5, 7, 0)
        };
        assert_eq!(
            check(&[ride(0, 5, 0), walk, ride(8, 12, 0)]).status,
            Status::Ok
        );
    }

    #[test]
    fn a_late_feeder_misses_the_transfer() {
        // Arrives 5 + 4 = 9, walks 2, the next ride leaves at 8.
        let result = check(&[ride(0, 5, 4), walk(5, 7, 4), ride(8, 12, 0)]);
        assert_eq!(result.status, Status::Unreachable);
        assert_eq!(
            result.reasons[0],
            Reason::TransferMissed {
                leg: 2,
                margin_minutes: -3
            }
        );
    }

    #[test]
    fn an_exact_transfer_still_works() {
        let result = check(&[ride(0, 5, 1), walk(5, 7, 1), ride(8, 12, 0)]);
        assert!(
            !result
                .reasons
                .iter()
                .any(|r| matches!(r, Reason::TransferMissed { .. })),
            "{:?}",
            result.reasons
        );
    }

    #[test]
    fn a_missed_transfer_by_seconds_counts_a_minute() {
        let feeder = Part {
            end: Timestamp::from_second(at(5).as_second() + 10).unwrap(),
            ..ride(0, 5, 0)
        };
        let result = check(&[feeder, ride(5, 9, 0)]);
        assert_eq!(
            result.reasons[0],
            Reason::TransferMissed {
                leg: 1,
                margin_minutes: -1
            }
        );
    }

    #[test]
    fn a_transfer_rmv_reports_as_impossible_is_missed() {
        let next = Part {
            unreachable: true,
            ..ride(8, 12, 0)
        };
        let result = check(&[ride(0, 5, 0), walk(5, 7, 0), next]);
        assert_eq!(result.status, Status::Unreachable);
        assert_eq!(
            result.reasons,
            [Reason::TransferMissed {
                leg: 2,
                margin_minutes: 1
            }]
        );
        // The first ride has no transfer before it.
        let first = Part {
            unreachable: true,
            ..ride(0, 5, 0)
        };
        assert_eq!(check(&[first]).status, Status::Ok);
    }

    #[test]
    fn a_departed_first_ride_is_unreachable() {
        let result = evaluate(&[walk(-5, 0, 0), ride(0, 5, 2)], at(3), 2);
        assert_eq!(result.status, Status::Unreachable);
        assert_eq!(
            result.reasons[0],
            Reason::Departed {
                leg: 1,
                minutes_ago: 1
            }
        );
    }

    #[test]
    fn a_late_arrival_is_delayed() {
        let result = check(&[ride(0, 5, 0), ride(6, 10, 0), walk(10, 12, 0)]);
        assert_eq!(result.status, Status::Ok);
        let late = Part {
            end: at(13),
            ..ride(6, 10, 0)
        };
        let result = check(&[ride(0, 5, 0), late]);
        assert_eq!(result.status, Status::Delayed);
        assert_eq!(
            result.reasons,
            [Reason::Delayed {
                leg: 1,
                side: Side::Arrival,
                minutes: 3
            }]
        );
        assert_eq!(result.max_delay_minutes, Some(3));
    }

    #[test]
    fn a_delay_below_the_threshold_is_ok() {
        let late = Part {
            end: at(6),
            ..ride(0, 5, 0)
        };
        assert_eq!(check(&[late]).status, Status::Ok);
        assert_eq!(evaluate(&[late], at(-10), 1).status, Status::Delayed);
    }

    #[test]
    fn an_early_or_late_departure_is_delayed() {
        for delay in [-1, 1] {
            let ride = Part {
                start: at(delay),
                ..ride(0, 5, 0)
            };
            let result = check(&[ride]);
            assert_eq!(result.status, Status::Delayed, "{delay}");
            assert_eq!(
                result.reasons,
                [Reason::Delayed {
                    leg: 0,
                    side: Side::Departure,
                    minutes: delay
                }]
            );
        }
    }

    #[test]
    fn without_realtime_data_the_status_says_so() {
        let first = Part {
            realtime: false,
            ..ride(0, 5, 0)
        };
        let second = Part {
            realtime: false,
            ..ride(6, 10, 0)
        };
        let result = check(&[first, second]);
        assert_eq!(result.status, Status::NoRealtime);
        assert_eq!(result.realtime, Realtime::None);
        assert_eq!(result.max_delay_minutes, None);
        assert_eq!(
            result.reasons,
            [Reason::NoRealtime { leg: 0 }, Reason::NoRealtime { leg: 1 }]
        );

        let result = check(&[first, ride(6, 10, 0)]);
        assert_eq!(result.status, Status::Ok);
        assert_eq!(result.realtime, Realtime::Partial);
        assert_eq!(result.reasons, [Reason::NoRealtime { leg: 0 }]);
    }

    #[test]
    fn the_most_important_reason_comes_first() {
        let cancelled = Part {
            cancelled: true,
            ..ride(8, 12, 0)
        };
        let result = check(&[ride(0, 5, 5), cancelled, ride(13, 15, 0)]);
        assert_eq!(result.status, Status::Cancelled);
        assert_eq!(result.reasons[0], Reason::LegCancelled { leg: 1 });
        assert!(
            result.reasons[1..]
                .iter()
                .all(|r| r.status() > Status::Cancelled),
            "{:?}",
            result.reasons
        );
    }

    #[test]
    fn a_walk_only_connection_is_ok() {
        let result = check(&[walk(0, 10, 0)]);
        assert_eq!(result.status, Status::Ok);
        assert_eq!(result.realtime, Realtime::Full);
        assert_eq!(result.max_delay_minutes, None);
    }

    #[test]
    fn names_the_statuses() {
        let names: Vec<&str> = [
            Status::Cancelled,
            Status::Unreachable,
            Status::Delayed,
            Status::NoRealtime,
            Status::Ok,
        ]
        .into_iter()
        .map(Status::as_str)
        .collect();
        assert_eq!(
            names,
            ["cancelled", "unreachable", "delayed", "no_realtime", "ok"]
        );
        for status in [Status::Cancelled, Status::NoRealtime] {
            assert_eq!(
                serde_json::to_value(status).unwrap(),
                serde_json::Value::from(status.as_str())
            );
        }
    }
}
