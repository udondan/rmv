# rmv

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/udondan/rmv/main/docs/banner-dark.webp">
  <source media="(prefers-color-scheme: light)" srcset="https://raw.githubusercontent.com/udondan/rmv/main/docs/banner-light.webp">
  <img alt="rmv – Rhein-Main transit, in your terminal. CLI + MCP." src="https://raw.githubusercontent.com/udondan/rmv/main/docs/banner-light.webp">
</picture>

[![Release](https://img.shields.io/github/v/release/udondan/rmv?filter=rmv-v*&label=release)](https://github.com/udondan/rmv/releases/latest)
[![Docker](https://img.shields.io/docker/v/udondan/rmv?sort=semver&label=docker)](https://hub.docker.com/r/udondan/rmv)
[![udondan/rmv MCP server](https://glama.ai/mcp/servers/udondan/rmv/badges/score.svg)](https://glama.ai/mcp/servers/udondan/rmv)
[![CI](https://github.com/udondan/rmv/actions/workflows/test.yml/badge.svg?branch=main)](https://github.com/udondan/rmv/actions/workflows/test.yml)
[![codecov](https://codecov.io/gh/udondan/rmv/graph/badge.svg)](https://codecov.io/gh/udondan/rmv)
[![Maintainability](https://qlty.sh/gh/udondan/projects/rmv/maintainability.svg)](https://qlty.sh/gh/udondan/projects/rmv)
[![License](https://img.shields.io/github/license/udondan/rmv)](https://github.com/udondan/rmv/blob/main/LICENSE)

CLI and MCP server for public transport departures and connections in the
Rhein-Main-Verkehrsverbund (RMV), with realtime status, cancellations and
disruption messages, on the [RMV OpenData API](https://www.rmv.de/s/de/rmv-open-data).

Work in progress.

You need your own access key for the API, which RMV issues on request. The
key is confidential and must not be passed on.

## License

[Apache-2.0](https://github.com/udondan/rmv/blob/main/LICENSE). The data
comes from the Rhein-Main-Verkehrsverbund (RMV) under the
[RMV terms of use](https://www.rmv.de/s/de/rmv-open-data/nutzungsbedingung).
