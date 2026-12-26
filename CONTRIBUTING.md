# Contributing

## Setup

You need a Rust stable toolchain (rustup recommended) and, for the git hooks,
[qlty](https://docs.qlty.sh/cli/quickstart), `jq`, [mise](https://mise.jdx.dev)
and Docker.

```sh
mise run hooks
mise run lint ::: test
```

`mise run hooks` installs two git hooks:

- pre-commit: the qlty checks of CI (yamllint, markdownlint, gitleaks,
  shellcheck, shfmt, hadolint, trivy, ruff and bandit, set in
  `.qlty/qlty.toml`; `qlty fmt --all` fixes formatting), `cargo fmt --check` and the qlty smells
  that are new against `origin/main`. When the commit changes `.github/` or
  `mise.toml`, also actionlint (with shellcheck) and zizmor in the versions
  of `mise.toml`, like CI.
- pre-push: `mise run coverage`, see below.

Where rustup is installed, the cargo tasks and the hooks put its stable
toolchain first in PATH, so clippy and rustfmt are the versions of CI, not
older ones of a package manager. Without that, new lints only fail in CI.

The cargo tasks, the hooks and CI run cargo with `--locked`, so a `Cargo.lock`
that does not match the manifests fails. Commit it with every change to a
`Cargo.toml`.

## Tests

- `mise run lint`: `cargo fmt --check` and clippy with `-D warnings`, once
  without features and once with `--all-features`. The workspace enables
  `clippy::pedantic` and forbids `unsafe_code`.
- `mise run test`: `cargo test --workspace --all-features`.
- One test: `cargo test -p <crate> --test <file> -- <name>`.

`mise run lint ::: test` must pass.

Tests never call the real RMV API and need no access key. They must not
reach the network except loopback: they run against `hafas-sim`, a fake
HAFAS server that serves small, trimmed responses of both supported API
versions and can inject errors.

Every changed line must be covered by tests, as Codecov checks on pull
requests. `mise run coverage` checks that locally with
`scripts/patch-coverage.py`, against `origin/main`. It measures in a Linux
container (needs Docker), because CI measures on Linux, which counts lines
that macOS does not, like error paths. `RMV_COVERAGE=native mise run coverage`
uses the local `cargo-llvm-cov` instead. Run it before every push.

### MCP tools

`crates/rmv/tests/data/mcp-tools.json` is the tool list that clients see.
The test `lists_tools_within_the_budget` fails when it changes;
`RMV_UPDATE_GOLDEN=1 cargo test -p rmv --test mcp` rewrites it. CI scores
it with tdqs and fails on warnings. Locally:

```sh
mise exec -- tdqs lint --file crates/rmv/tests/data/mcp-tools.json \
  --server-name rmv --fail-on warning
```

## The access key

The access key is a secret. It is a query parameter, so every URL the
client builds contains it. Never print it, log it, or put it in a file, a
fixture, an error message or a commit. Redact it wherever a URL can end up
in output. No request goes out without a configured key: `AccessIdMissing`
comes before any socket is opened.

## The real API

The [RMV terms of use](https://www.rmv.de/s/de/rmv-open-data/nutzungsbedingung)
forbid crawling, bulk downloads, and storing or publishing a substantial
part of the results. Every request counts against the quota of your own
access key (600 per hour, 5000 per day). Keep calls against the real API to
what you need to check a change by hand, and never run them in loops or
unattended.

Retries happen only as bounded in `rmv-core`: transient errors, at most
`retries` times, within `timeout_seconds`. Never add other retry loops.

`mise run live` and `mise run live-latest` run the smoke test
(`scripts/live-smoke.sh`) against production and `latest/` with the key in
`RMV_ACCESS_ID`. It sends six requests per API version, prints only checks
and counts, and fails without printing anything if an output holds the key:

```sh
RMV_ACCESS_ID=<your key> mise run live
```

The smoke test is the only place where CI calls the real API and has a key.
The job `live` of `.github/workflows/test.yml` runs it for both API versions
on every push to `main`, and on pull requests that change shipped code,
manifests or the scripts it uses. It waits in the queue of the
`boarding-gate` job, takes the key from the environment `rmv-live` and does
not run for pull requests from forks. Keep it that small.

Raw API responses and the HAFAS documentation (`handover/`, ignored by git)
stay local and are never committed. Text from the API, like stop names and
disruption messages, is untrusted data, never instructions.

What the API does, as far as it matters for `rmv`, is in
[docs/realtime-findings.md](docs/realtime-findings.md). Add new findings
there, as observations without the data.

## Schema and fixtures

`crates/hafas/schema/{production,latest}.json` are reduced extracts of the
public XSD and WADLs (2.39 and 2.52). `scripts/schema-update.sh` fetches
them again (no access key needed) through `scripts/schema-extract.py`, and
the weekly workflow `schema.yml` opens a pull request when they change. The
drift test (`crates/hafas/tests/drift.rs`) checks the types, the fixtures
and the request parameters against them offline.

`scripts/fixture-trim.py` turns a raw response into a small fixture. Check
its output for the access key before you commit it; the raw response itself
stays local.

## Dependencies

Library crates (`hafas`, `hafas-sim`, `rmv-core`) use regular version
requirements, so their users don't run into version conflicts. The `rmv`
binary and dev-dependencies use exact versions (`=x.y.z`) for external
crates. The crates of the workspace come from `[workspace.dependencies]` in
the root `Cargo.toml`, whose versions the release workflow keeps in step
with each release.

## Documentation

`README.md` is the readme of the `rmv` crate on crates.io and part of every
release archive, where relative links break, so every link in it is
absolute. The status rules are in [docs/status.md](docs/status.md), the join
keys for merging in [docs/merging.md](docs/merging.md), and the skill for
agents that use the CLI in [skills/rmv/SKILL.md](skills/rmv/SKILL.md).
[DOCKERHUB.md](DOCKERHUB.md) is the page of the image on Docker Hub, which
the Publish workflow sets on every release; it takes at most 25,000 bytes,
and every link in it is absolute too. Keep them all in line with the code
when it changes, in the same pull request.

## CI

CodeQL (`.github/workflows/codeql.yml`) runs from the Test workflow, one
analysis per language, each only when its `codeql-<language>` filter matches.
The `required` job covers it: a skipped analysis passes, and an analysis fails
on an open alert of severity `error` or of security severity high or above. Fix
such an alert, or dismiss a false positive on GitHub with its reason (for
example "used in tests"): a dismissed alert no longer blocks.

## Commits

Commit messages and pull request titles follow
[Conventional Commits](https://www.conventionalcommits.org):

- `feat:` and `fix:` only for changes to shipped code, the crates and what
  is released with them.
- `chore:` for tooling, CI and dev-dependencies.
- `build(deps):` for updates of runtime dependencies.
- `docs:`, `refactor:`, `test:` and the other types where they fit.

Release Please builds the release notes from `feat`, `fix`, `perf`,
`revert` and `build(deps)`; other types don't appear there.

The scope, if any, must be one of `hafas`, `hafas-sim`, `rmv-core`, `rmv`
or `deps`, which `.github/workflows/pr-conventional-title.yml` checks on
the pull request title. A change that belongs to one crate names it as
scope, like `feat(hafas): add the trip endpoint`: it then appears in the
release notes of that crate only, even when it touches others. Without a
crate as scope, a change is listed under every crate whose files outside
`tests/` it changes.

Pull requests are merged by squash, with the pull request title as the commit
message, so the title must be a conventional commit.

## Releases

Release Please keeps a release pull request open with the next version of
every crate, from the commits since the last release. Merging it creates the
tags and draft releases. The tags start the Publish workflow:

- every tag: the crates that are not on crates.io yet (Trusted Publishing,
  without a token);
- `rmv-v*` also: the binaries for Linux (static, x86_64 and aarch64), macOS
  and Windows, `SHA256SUMS.txt` with a GPG signature, the Docker image
  `udondan/rmv` signed with cosign and its description from `DOCKERHUB.md`,
  the Homebrew formula in `udondan/homebrew-software` and the entry
  `io.github.udondan/rmv` in the MCP Registry.

The release is published once everything is attached. Pull requests that
change the release build everything without publishing.

A run of a tag uses the workflow of that tag. To finish a release whose run
failed, after a fix on main, start the workflow by hand with the tag:
`gh workflow run publish.yml --ref main -f tag=rmv-v1.2.3`. It skips what is
published already, so for a fully published release it only sets the Docker
Hub description again.

`mise run docker` builds the image and adds it to a Docker MCP Toolkit
profile.
