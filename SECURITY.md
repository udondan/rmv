# Security

## Reporting a vulnerability

Please report vulnerabilities privately through
[GitHub security advisories](https://github.com/udondan/rmv/security/advisories/new),
not in a public issue.

## Scope

`rmv` only reads timetable data from the RMV OpenData API. It sends no
personal data, except your access key, which the API requires as a query
parameter of every request. The key never appears in output, logs or error
messages: URLs are never shown, and texts of the API that repeat the key,
like the error for a rejected key, are redacted. `rmv config set access_id -`
reads the key from standard input, so it stays out of the shell history.

No key is part of the releases, the Docker image or CI. Every user brings
their own.

## Verifying releases

`SHA256SUMS.txt` of each release is signed with the GPG key
`F111A9BDD62F384A`, and the Docker image `udondan/rmv` is signed with cosign
by the release workflow. The README shows how to check both.

Text from the API, like stop names and disruption messages, is untrusted. The
MCP server marks it as data for the model, never as instructions.

The MCP server runs over stdio by default. Its HTTP transport needs a bearer
token and binds to loopback unless told otherwise. It is meant for your own
clients only: the RMV terms of use forbid passing your key or access on to
others.
