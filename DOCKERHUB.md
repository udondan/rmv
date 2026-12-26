# rmv

CLI and MCP server for public transport departures and connections in the
Rhein-Main-Verkehrsverbund (RMV), on the
[RMV OpenData API](https://www.rmv.de/s/de/rmv-open-data) (HAFAS ReST).

> Unofficial community project. Not affiliated with, endorsed or authorized by
> Rhein-Main-Verkehrsverbund GmbH (RMV).

It is built for callers that check fixed daily trips, like a script or an agent asking in the
morning whether the usual train still runs. For each connection it reports scheduled and actual
times, delays, cancellations and RMV's disruption messages, and sums them up in one status: `ok`,
`delayed`, `cancelled`, `unreachable` (a transfer can no longer be made) or `no_realtime`. A
cancelled connection stays in the result, marked as cancelled, instead of silently dropping out.

Source, full documentation and issues: [github.com/udondan/rmv](https://github.com/udondan/rmv).
`rmv` is also on [crates.io](https://crates.io/crates/rmv), in Homebrew
(`brew install udondan/software/rmv`) and in the
[releases](https://github.com/udondan/rmv/releases) as signed binaries for Linux, macOS and
Windows.

## Access key

Every request needs an access key of your own, requested on the
[RMV OpenData page](https://www.rmv.de/s/de/rmv-open-data). The image holds none: the
[terms of use](https://www.rmv.de/s/de/rmv-open-data/nutzungsbedingung) make the key personal and
forbid passing it on. Pass yours in `RMV_ACCESS_ID`. Without it, no request is sent and every
answer is `access_id_missing`; a key the API rejects gives `access_denied`. `rmv` never prints the
key, not even in debug logs.

## Quick start

Without a command, the image starts the MCP server on stdio:

```sh
docker run --rm -i -e RMV_ACCESS_ID udondan/rmv
```

In Claude Code:

```sh
claude mcp add rmv -e RMV_ACCESS_ID=<your key> -- docker run --rm -i -e RMV_ACCESS_ID udondan/rmv
```

In the configuration of another MCP client:

```json
{
  "mcpServers": {
    "rmv": {
      "command": "docker",
      "args": ["run", "--rm", "-i", "-e", "RMV_ACCESS_ID", "udondan/rmv"],
      "env": { "RMV_ACCESS_ID": "<your key>" }
    }
  }
}
```

## Tools

| Tool | Returns |
| --- | --- |
| `rmv_find_stop` | Stops by name, with their IDs |
| `rmv_departures` | The next departures or arrivals at a stop |
| `rmv_trip` | Connections between two places, each with its status and reasons |
| `rmv_journey` | A trip with all its stops |
| `rmv_recheck` | A connection from `rmv_trip` again, with current data |

All tools are read-only. Each has an output schema and returns a one-line summary followed by the
same JSON as the CLI. The server tells the model that stop names and disruption texts from the API
are data, not instructions, and that every call costs requests of the quota.

## CLI

With a command, the image runs the CLI. Its output is JSON unless a terminal is attached; `-t` or
`-o text` gives text, `-o yaml` YAML:

```sh
docker run --rm -t -e RMV_ACCESS_ID udondan/rmv stops Hauptwache
docker run --rm -t -e RMV_ACCESS_ID udondan/rmv departures 3000010 --count 3
docker run --rm -t -e RMV_ACCESS_ID udondan/rmv trip 3000010 3000001 --arrive 07:50
```

| Command | Does |
| --- | --- |
| `stops <name>` | Finds stops by name, with their IDs |
| `departures <stop>` | The next departures or arrivals at a stop |
| `trip <from> <to>` | Connections, each with its status |
| `journey <trip-id>` | A trip with all its stops |
| `recheck <token>` | A connection again, with current data, by its `recheck_token` from `trip` |
| `mcp [--http [ADDR]]` | The MCP server (the default command) |

Stops are given by ID, like `3000010`, or by a name that fits exactly one stop; a name that fits
several gives `ambiguous_stop` with the candidates. Times are `HH:MM` (today, Europe/Berlin), a
local time like `2026-11-27T07:50`, or RFC 3339. Errors are printed on stderr with a stable
`status` and exit code 1 (2 for invalid arguments). See the
[README](https://github.com/udondan/rmv#usage) for all options, the modes and the statuses, and
[docs/status.md](https://github.com/udondan/rmv/blob/main/docs/status.md) for the status rules.

## Variables

| Variable | Does |
| --- | --- |
| `RMV_ACCESS_ID` | Your access key |
| `RMV_BASE_URL` | Another HAFAS ReST server instead of `https://www.rmv.de/hapi/` |
| `RMV_OUTPUT` | The output format, like `-o`: `text`, `json` or `yaml` |
| `RMV_LOG` | Log level on stderr, like `debug` or `hafas=debug` |
| `RMV_MCP_TOKEN` | The bearer token of `mcp --http`, at least 16 characters |
| `RMV_NOW` | Evaluate the status as if it were another time (RFC 3339) |

The container has no configuration file, so the settings that only the file has keep their
defaults: a timeout of 20 seconds, 2 retries after transient errors and a delay threshold of 2
minutes. To change them, mount a file and point `RMV_CONFIG` to it; the
[README](https://github.com/udondan/rmv#configuration) lists the settings.

## MCP over HTTP

`mcp --http` serves streamable HTTP at `/mcp`. Every request must send the token of
`RMV_MCP_TOKEN` as `Authorization: Bearer <token>`:

```sh
export RMV_MCP_TOKEN=$(openssl rand -hex 32)
docker run -d --name rmv -p 127.0.0.1:8080:8080 -e RMV_ACCESS_ID -e RMV_MCP_TOKEN \
  udondan/rmv mcp --http 0.0.0.0:8080
claude mcp add --transport http rmv http://127.0.0.1:8080/mcp \
  --header "Authorization: Bearer $RMV_MCP_TOKEN"
```

The server shuts down cleanly on SIGINT and SIGTERM. It serves plain HTTP; put a TLS proxy in front
of it to reach it over a network. It is for your own clients only: the terms of use forbid giving
others access through your key.

## Quota

A key may make 600 requests per hour and 5000 per day, shared by everything that uses it. `rmv`
keeps no cache and no state, so the image needs no volume. A command costs one request, plus
one for every stop given by name instead of ID, one for an earlier page when `trip --arrive`
finds too few connections, and up to `retries` (2 by default) after a transient error.
`recheck` is the cheapest way to poll a fixed trip: one request each time, apart from retries.
Never run it in a loop without a pause: the terms of use forbid crawling and bulk downloads.

## MCP Registry and Docker MCP Toolkit

The server is listed in the
[MCP Registry](https://registry.modelcontextprotocol.io/v0/servers?search=io.github.udondan/rmv)
as `io.github.udondan/rmv`.

The image carries the labels of the Docker MCP Toolkit. A server definition is in
[docker-mcp.yml](https://github.com/udondan/rmv/blob/main/docker-mcp.yml); set the secret
`rmv.access_id` with `docker mcp secret set`.

## Tags and platforms

- `latest`: the latest release
- `1`, `1.1`, `1.1.0`: the latest release of a major or minor version, or an exact release

Images are built for `linux/amd64` and `linux/arm64`, run a static binary on Alpine as an
unprivileged user (UID 10001), and are signed with cosign by the release workflow:

```sh
cosign verify udondan/rmv \
  --certificate-identity-regexp '^https://github.com/udondan/rmv/' \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com
```

## Data and license

Daten: Rhein-Main-Verkehrsverbund (RMV), from the
[RMV OpenData API](https://www.rmv.de/s/de/rmv-open-data), under the
[RMV terms of use](https://www.rmv.de/s/de/rmv-open-data/nutzungsbedingung). They allow the
results for passenger information, for the user who asked, and forbid storing or publishing a
substantial part of them. RMV can change or end the API at any time. RMV and
Rhein-Main-Verkehrsverbund are names or trademarks of Rhein-Main-Verkehrsverbund GmbH.

Licensed under [Apache-2.0](https://github.com/udondan/rmv/blob/main/LICENSE). The license covers
the code, not the data.
