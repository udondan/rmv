#!/usr/bin/env bash
# Downloads the XSD and the WADLs of the RMV API, production and latest/, and
# writes their reduced extract to crates/hafas/schema/. Needs no access key:
# the schema and the WADLs are public. Costs 16 requests.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

agent='rmv-schema-update (+https://github.com/udondan/rmv)'
services=(arrivalBoard departureBoard journeyDetail location.name location.nearbystops recon trip)

fetch() {
	local name=$1 base=$2 xsd=$3
	mkdir -p "$work/$name"
	curl -sSf --retry 2 --connect-timeout 15 -A "$agent" -o "$work/$name/rest.xsd" "$base/xsd/$xsd"
	for service in "${services[@]}"; do
		curl -sSf --retry 2 --connect-timeout 15 -A "$agent" -o "$work/$name/$service.wadl" "$base/$service?wadl"
	done
	python3 -I "$root/scripts/schema-extract.py" "$work/$name" >"$root/crates/hafas/schema/$name.json"
}

mkdir -p "$root/crates/hafas/schema"
fetch production https://www.rmv.de/hapi rest-2.39.xsd
fetch latest https://www.rmv.de/hapi/latest rest-2.52.xsd
