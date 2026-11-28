# Connection status

Every connection that `trip` or `recheck` (or the MCP tools `rmv_trip` and
`rmv_recheck`) returns has a `status`, a list of `reasons`, a `realtime`
level and `max_delay_minutes`. The status answers one question: can the
connection still be taken as planned? It is computed in
`crates/rmv-core/src/status.rs` from the connection, the current time and
the delay threshold; no extra request is made.

The rules rest on how RMV reports realtime data, see
[realtime-findings.md](https://github.com/udondan/rmv/blob/main/docs/realtime-findings.md).

## Which connections are checked

By default `trip` asks RMV with `rtMode=INFOS`: the connections are found on
the timetable, and realtime data is added to them. A connection whose train
is cancelled stays in the result, marked as cancelled, so a caller polling
"its" connection learns about the cancellation. `recheck` always uses this
mode.

`--realtime-routing` (`realtime_routing: true`) uses `rtMode=REALTIME`
instead and routes on the realtime timetable. That finds connections that
only exist because of delays, like an earlier train running late. Cancelled
rides and missed transfers then drop out of the result instead of being
marked.

Only rides count, which are legs of type `JNY`. Walks and transfers have no
realtime data and cannot be cancelled.

## Statuses

From most to least important; a connection has the most important status
any of its reasons gives:

| Status | Meaning |
| --- | --- |
| `cancelled` | A ride, or boarding or alighting at a stop of it, is cancelled. |
| `unreachable` | A transfer can no longer be made, or the first ride has left already. |
| `delayed` | The arrival is late by at least the threshold, or the departure is off by a minute or more. |
| `no_realtime` | No ride has realtime data; the times are the timetable. |
| `ok` | As planned, as far as the realtime data tells. |

## Reasons

`reasons` lists why, most important first. `leg` is the index in `legs`, walks
included.

| `kind` | Gives | When |
| --- | --- | --- |
| `leg_cancelled` | `cancelled` | RMV marks the ride as cancelled (`cancelled` of the leg). |
| `stop_cancelled` | `cancelled` | Boarding (`side: departure`) or alighting (`side: arrival`) is not possible: RMV marks the stop as cancelled, or its departure (`cancelledDeparture`) or arrival (`cancelledArrival`). |
| `transfer_missed` | `unreachable` | The ride leaves before the previous ride arrives plus the scheduled time of the walks in between, both by their actual times; `margin_minutes` is then negative. Or RMV marks the ride as not reachable (`reachable: false`); `margin_minutes` is then the time the times leave. |
| `departed` | `unreachable` | The first ride left `minutes_ago` minutes ago, by its actual time. |
| `delayed` | `delayed` | The first ride departs `minutes` off its schedule (early is negative, any whole minute counts), or the last ride arrives `minutes` late, at least the threshold. |
| `no_realtime` | `no_realtime` | The ride has no realtime data. It makes the status `no_realtime` only if no ride has any; otherwise it is listed but the status comes from the other reasons. |

A ride has realtime data when RMV gives a realtime time or a forecast
(`prognosisType`) for its start or end, or marks it as cancelled. A
cancellation counts even when RMV gives no realtime time for it, which is
the usual case.

Delays in the middle of a connection only matter through the transfers: a
late ride that still makes its transfer changes nothing for the caller.

The threshold is `delay_threshold_minutes` in the configuration, 2 minutes by
default.

## Other fields

- `realtime`: `full` if every ride has realtime data, `partial` if some do,
  `none` if none do.
- `max_delay_minutes`: the largest departure or arrival delay of a ride with
  realtime data, early being negative. Absent without realtime data.
- `departure` and `arrival` of the connection, and of each leg: `scheduled`,
  `actual` (the best known time: with realtime data the expected one, else
  the timetable) and `delay_minutes`. The times of the connection are those
  of its first and last leg; a walk at either end moves with the delay of
  the ride next to it.
- `stay_seated` is always false: RMV does not say whether passengers stay in
  the vehicle between two legs.
- `recheck_token`: pass it to `recheck` for the same connection with current
  data.
- `realtime_as_of` of the result: when RMV last updated its realtime data.

## Polling a fixed trip

A caller checking the same connection every few minutes in the morning
would:

1. ask `trip FROM TO --arrive HH:MM` (the latest arrival) once. The
   connections arriving last before that time come together with the
   earlier ones;
2. find its usual connection, keep its `recheck_token` and look at `status`;
3. ask `recheck <token>` every few minutes, one request each;
4. on `cancelled` or `unreachable`, switch to an earlier connection whose
   status is `ok` or `delayed`, and read `reasons` to explain why.

Nothing is cached: every call asks RMV again and counts against the quota of
the access key (600 per hour, 5000 per day).
