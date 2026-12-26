# Notes for coding agents

Instructions for coding agents. `CLAUDE.md` is a symlink to this file.

Read [CONTRIBUTING.md](CONTRIBUTING.md) before you change anything: its rules for setup, tests
and commits apply to agents too.

## Layout

Cargo workspace:

- `crates/hafas`: neutral client for the HAFAS ReST API, dialect versions
  2.39 and 2.52. Must not contain anything specific to RMV (no base URL
  default, no access key policy).
- `crates/hafas-sim`: fake HAFAS server for tests. Its fixtures are small,
  trimmed responses, one set per API version.
- `crates/rmv-core`: everything specific to RMV on top of `hafas`:
  configuration, the access key, bounded retries, stop resolution, connection
  status and the output model.
- `crates/rmv`: the binary (CLI and `rmv mcp`).

## Documentation

- When a change touches what the docs describe, update every document that
  describes it in the same change: README.md, SECURITY.md, docs/status.md,
  docs/merging.md, skills/rmv/SKILL.md and DOCKERHUB.md (see CONTRIBUTING.md).
- DOCKERHUB.md is the page on Docker Hub, set by the publish workflow on
  every release. Keep its quick start, variables, MCP tools, commands and tags
  in step with the README. Docker Hub takes at most 25,000 bytes, and every
  link must be an absolute URL.
