# Contributing

## Setup

You need a Rust stable toolchain (rustup recommended) and, for the git hooks,
[qlty](https://docs.qlty.sh/cli/quickstart), `jq`, [mise](https://mise.jdx.dev)
and Docker.

```sh
make hooks   # pre-commit: qlty, rustfmt, workflow lints; pre-push: patch coverage
make lint test
```

## Tests

Tests never call the real RMV API and need no access key. They run against
`hafas-sim`, a fake HAFAS server on loopback that serves small, trimmed
responses of both supported API versions and can inject errors.

Every changed line must be covered by tests, as Codecov checks on pull
requests. `make coverage` checks that locally in a Linux container;
`RMV_COVERAGE=native make coverage` uses the local `cargo-llvm-cov`.

## The real API

Every request counts against the quota of your own access key (600 per hour,
5000 per day). Keep calls against the real API to what you need to check a
change by hand, and never run them in loops or unattended. Never commit raw
responses: the RMV terms of use forbid publishing a substantial part of the
results.

What the API does, as far as it matters for `rmv`, is in
[docs/realtime-findings.md](docs/realtime-findings.md). Add new findings
there, as observations without the data. `make live` and `make live-latest`
run the smoke test against production and `latest/` with your key; it sends
six requests per version and prints only checks and counts.

## Documentation

`README.md` is the readme of the `rmv` crate on crates.io and part of every
release archive, where relative links break, so every link in it is
absolute. The status rules are
in [docs/status.md](docs/status.md), the join keys for merging in
[docs/merging.md](docs/merging.md), and the skill for agents that use the
CLI in [skills/rmv/SKILL.md](skills/rmv/SKILL.md). Keep them in line with
the code when it changes.

## Commits

Conventional commits, see [AGENTS.md](AGENTS.md). Pull requests are squash
merged with their title, which therefore must be a conventional commit too.

## Releases

Release Please keeps a release pull request open with the next version of
every crate, from the commits since the last release. The first release is
1.0.0, set by `release-as` in `release-please-config.json`, which must be
removed once 1.0.0 is out. Merging it creates the tags and draft releases. The tags start the
Publish workflow:

- every tag: the crates that are not on crates.io yet (Trusted Publishing,
  without a token; `hafas-sim` is not published);
- `rmv-v*` also: the binaries for Linux (static, x86_64 and aarch64), macOS
  and Windows, `SHA256SUMS.txt` with a GPG signature, the Docker image
  `udondan/rmv` signed with cosign, the Homebrew formula in
  `udondan/homebrew-software` and the entry `io.github.udondan/rmv` in the
  MCP Registry.

The release is published once everything is attached. Pull requests that
change the release build everything without publishing.

`mise run docker` builds the image and adds it to a Docker MCP Toolkit
profile.
