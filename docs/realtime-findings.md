# Realtime findings

These are observations of how the RMV OpenData API (HAFAS ReST, production
2.39.1 and `latest/` 2.52.0) reports stops, realtime data and errors. They
come from a small number of manual calls in Frankfurt am Main on 2026-11-28
and from the HAFAS documentation. They are the basis for the conversion and
status rules of `rmv`. No responses are published here: the terms of use
forbid it, and the fixtures of the tests are small, trimmed extracts.

## Versions

- Every response, errors included, carries `serverVersion` and
  `dialectVersion` (production `2.39.1`/`2.39`, `latest/` `2.52.0`/`2.52`).
  `rmv` logs them at debug level and warns once when the server is newer
  than the newest version the tests cover.
- The HTTP status of errors changed in 2.42: `API_QUOTA` 400 → 429,
  `API_TOO_MANY_REQUESTS` 429 → 403, `API_AUTH` 403 → 401, and servers can
  keep the old codes. `rmv` therefore maps errors by `errorCode` and uses
  the HTTP status only when there is no error body.
- 2.42 replaces the leg attribute `waiting` with `waitingState`; `rmv` reads
  both. 2.44 removes `withMastNames` from `location.name`, so `rmv` never
  sends it. 2.45 adds on-demand legs to `trip` by default (`includeDrt`).
- HAFAS JSON sometimes has a single object where the schema has a list.
  The client takes both.

## Errors

- Errors can come as XML even with `format=json`. A request without
  `accessId` returned HTTP 400 with
  `<Error errorCode="API_PARAM" errorText="Missing value for required param accessId" …/>`,
  in both versions. An invalid key returned `API_AUTH`, as JSON or XML. The
  client picks the parser by `Content-Type`.
- **The error text of `API_AUTH` repeats the key that was sent**
  ("access denied for … on location.name"). `rmv` redacts the key in every
  text from the API before it shows it, besides never showing URLs.
- The quota error is `API_QUOTA` ("Quota exceeded for 'key' on 'service'"),
  answered as `rate_limited`. It is never retried.

## Stops and IDs

- `extId` is the RMV number of a stop (Frankfurt Hbf `3000010`, Hauptwache
  `3000001`). `id` is a HAFAS location string like
  `A=1@O=…@X=…@Y=…@L=3000010@`; `A=1@L=3000010@` is enough as input.
- The DHID, the German stop ID like `de:06412:10`, is in `altId` of stops
  and of departures. `rmv` puts it in `dhid`.
- A departure board of a station returns the departures of the whole
  complex: for Frankfurt Hbf also the underground platforms (Hbf tief) and
  nearby tram stops. Each departure names its own stop, which `rmv` keeps in
  `stop`.
- Products have a class `cls`, one bit per kind of vehicle; the table is in
  the README. Long-distance trains have their train number as `line`, like
  `277`, not the line name.

## Cancellations

- A cancelled departure has `cancelled: true`, `reachable: false` and no
  `rtTime`, often with notes of type `R` (`text.realtime.journey.cancelled`,
  `text.realtime.stop.cancelled`). **Consequence:** a cancellation must not
  be dropped because the entry has no realtime time. `cancelled` takes
  precedence over `no_realtime`.
- `partCancelled` marks a trip that is cancelled only on part of its route;
  `rmv` then sets `cancelled` of the departure, not `trip_cancelled`.
- `journeyDetail` has `cancelled` for the whole trip and
  `cancelledDeparture`/`cancelledArrival` per stop. A trip whose every stop
  is cancelled counts as cancelled.
- RMV passes short-lived states through: a tram marked as cancelled was
  running again a few minutes later. A single cancelled answer can change
  with the next request.

## Realtime data

- `rtDate`/`rtTime` are the forecast, `date`/`time` the timetable, both in
  local time without an offset; `rmv` converts them to RFC 3339 with the
  offset of Europe/Berlin. `rtTrack` and `track` work the same way.
- `prognosisType` (like `PROGNOSED`) says that a forecast exists. Without it
  and without `rtTime`, the stop has no realtime data.
- `planRtTs` is the time of the realtime data. It was 18 seconds old in the
  morning test. `rmv` gives it as `realtime_as_of`.
- Disruption messages (HIM) come with the departures, legs and journeys
  they affect, in `Messages.Message[]`, with `head`, an HTML `text` and
  their validity. At Frankfurt Hbf 68 of 181 departures carried one. `rmv`
  turns the HTML into text.
- `himsearch` returns every active message of the area, about 1 MB. `rmv`
  does not use it: fetching everything would be a bulk download.

## Searches

- `trip` takes `rtMode`. By the HAFAS documentation, `INFOS` searches the
  timetable and adds realtime data, so cancelled rides stay in the result,
  and `REALTIME` searches the realtime timetable. There is no `INFOSONLY`.
  `rmv` uses `INFOS` by default and `REALTIME` for `--realtime-routing`.
- `trip` returns `scrB` and `scrF` for the page before and after; `rmv`
  passes them as `page_cursor`. `numF` plus `numB` may be at most 6, and
  `maxChange` 0 to 11.
- `searchForArrival=1` searches by arrival.
- Each connection carries `ctxRecon`. `recon` with it returns the same
  connection with current data, which `rmv recheck` uses.
- Departure and arrival boards know only `rtMode` `OFF` and
  `SERVER_DEFAULT` and have no paging context. `rmv` pages on by the time of
  the last departure plus one minute.

## Coverage

The API covers the RMV area. Long-distance trains appear where they stop in
it. At the same moment, a wider source based on the national timetable data
had every RMV departure at Frankfurt Hbf, with delays mostly equal to the
minute, but lacked three of four cancellations that RMV reported and all of
its disruption messages. RMV is more complete for its area; other sources
cover more area.
