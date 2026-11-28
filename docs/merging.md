# Merging with other sources

RMV is the most complete source for cancellations and disruption messages in
its area, while journey planners built on the national timetable data cover
far more area. A caller that wants both asks each source and merges the
answers. This page lists the keys to join them on. It describes the output
of `rmv`; how the other side is read is up to the caller.

The output keeps generic field names and units: times in RFC 3339 with
offset, delays in whole minutes, `scheduled`/`actual`/`delay_minutes` for
every time, modes like `SUBURBAN`, and the same `status` and `reasons` for
connections. Two fields exist for merging in particular:

- `dhid` on stops and stop events: the German stop ID (DHID) like
  `de:06412:10`, or for a platform `de:06412:10:16:16`;
- `realtime_as_of` on results: when RMV last updated its realtime data, to
  tell which side is newer.

## Stops

Join on the DHID. RMV's own IDs (`3000010`) mean nothing elsewhere.

- Stop IDs of GTFS feeds of the national data (DELFI) contain the DHID,
  often with a prefix for the feed and a suffix like `_G` for the station.
  Strip those before comparing.
- A station is the first three parts (`de:06412:10`); further parts name an
  area or platform. Compare at station level unless both sides name
  platforms.
- A departure board of RMV covers the whole station complex. Each departure
  has its own `stop.dhid`, so filter or group by it.
- `dhid` is absent where RMV has none, like for addresses or `LAT,LON`.

## Departures

Join on station DHID, scheduled minute and line:

- `stop.dhid`, cut to the station;
- `stop.scheduled`, to the minute;
- `line`, like `S8` or `12`.

Long-distance trains are the exception: RMV gives the train number as
`line` (`277`), other sources often the line (`ICE 12`). Fall back to mode
plus scheduled minute, or compare the train number where the other side
has one.

When both sides have a departure:

- A cancellation from either side wins (`cancelled` for the stop,
  `trip_cancelled` for the whole ride). RMV often has cancellations that
  others lack, and the other way round is rare.
- Delays usually agree to the minute. Where they differ, take the side with
  the newer realtime data; RMV gives its age in `realtime_as_of`.
- `alerts` usually come only from RMV.

## Trips

There is no shared trip ID. `trip_id` of `rmv` is a HAFAS reference that
only `rmv journey` understands. Match a ride by its line, its first stop
(DHID) and its scheduled departure there, or by the departure at the stop
where both sides see it.

## Connections

Connections of two planners rarely match leg by leg, since each picks its
own transfers. Compare them by their rides: the same line from the same
station at the same scheduled minute is the same ride. A connection of one
side whose ride the other side reports as cancelled is cancelled, whatever
its own status says.
