# Security

## Reporting a vulnerability

Please report vulnerabilities privately through
[GitHub security advisories](https://github.com/udondan/rmv/security/advisories/new),
not in a public issue.

## Scope

`rmv` only reads timetable data from the RMV OpenData API. It sends no
personal data, except your access key, which the API requires as a query
parameter of every request. The key never appears in output, logs or error
messages.

Text from the API, like stop names and disruption messages, is untrusted. The
MCP server marks it as data for the model, never as instructions.

The MCP server runs over stdio by default. Its HTTP transport needs a bearer
token and binds to loopback unless told otherwise. It is meant for your own
clients only: the RMV terms of use forbid passing your key or access on to
others.
