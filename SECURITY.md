# Security

## Reporting a vulnerability

Please report vulnerabilities privately through
[GitHub security advisories](https://github.com/udondan/rmv/security/advisories/new),
not in a public issue.

## Scope

`rmv` only reads timetable data from the RMV OpenData API. It changes
nothing there and needs no elevated rights. It sends no personal data,
except your access key, which the API requires as a query parameter of
every request. No request is sent without a key.

The key never appears in output, logs or error messages: the debug log shows
request URLs without it, errors of the HTTP client leave out the URL, and
texts of the API that repeat the key, like the error for a rejected key, are
redacted. `rmv config set access_id -` reads the key from standard input, so
it stays out of the shell history.

The key is stored in plain text in `config.toml`, in `~/.config/rmv` (or
below `$XDG_CONFIG_HOME`) on Linux and macOS and below `%APPDATA%` on
Windows, or in the file `RMV_CONFIG` names. `RMV_ACCESS_ID` sets it without
a file. On Linux and macOS the configuration file is written with mode
`0600`, and so is the log file of `RMV_LOG_FILE`, also when it existed with
other permissions. `rmv` keeps no cache and no other state, so no answer of
the API is stored.

No key is part of the releases or the Docker image; every user brings their
own. CI has a key only for the live smoke test, as a secret of the
environment `rmv-live`. That job does not run for pull requests from forks,
and it fails without printing anything if an output holds the key.

Text from the API, like stop names and disruption messages, is untrusted.
The instructions of the MCP server tell the model to treat it as data, never
as instructions.

The MCP server runs over stdio by default. `rmv mcp --http` binds to
`127.0.0.1:8080` unless given another address, and needs a bearer token of
at least 16 characters in `RMV_MCP_TOKEN`, which every request must send. On
a loopback address it also checks the `Host` header against DNS rebinding.
The server is meant for your own clients only: the RMV terms of use forbid
passing your key or access on to others. The Docker image runs as the
unprivileged user `10001`.

## Verifying releases

`SHA256SUMS.txt` of each release is signed with the GPG key
`F111A9BDD62F384A`, and the Docker image `udondan/rmv` is signed with cosign
by the release workflow. The
[README](https://github.com/udondan/rmv#installation) shows how to check
both.
