#!/usr/bin/env bash
# A smoke test of rmv against the real RMV API: six requests, one per
# command and endpoint. It needs the access key in RMV_ACCESS_ID.
#
#   scripts/live-smoke.sh <rmv binary> [base URL]
#
# The base URL defaults to production; `https://www.rmv.de/hapi/latest/` tests
# the newest version of the API.
#
# The answers stay in a temporary directory that is removed at the end. The
# output only names the checks and counts, never data of the API: CI logs are
# public, and the terms of use of the RMV forbid publishing the results. Every
# output is checked for the access key before anything is printed.
set -euo pipefail

if [[ $# -lt 1 || $# -gt 2 ]]; then
  echo "usage: $0 <rmv binary> [base URL]" >&2
  exit 2
fi
rmv=$1
if [[ -z "${RMV_ACCESS_ID:-}" ]]; then
  echo "RMV_ACCESS_ID is not set" >&2
  exit 2
fi
if [[ $# -eq 2 ]]; then
  export RMV_BASE_URL=$2
fi

dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
# No configuration file of the user: only the variables and this file count.
# `latest/` sometimes takes longer than the default 20 seconds for the first
# request. The timeout bounds a request with all its retries, so a longer one
# sends no more requests.
export RMV_CONFIG="$dir/config.toml"
echo "timeout_seconds = 60" >"$RMV_CONFIG"
unset RMV_NOW RMV_LOG RMV_LOG_FILE RMV_OUTPUT

HAUPTBAHNHOF=3000010
HAUPTWACHE=3000001

# Runs rmv with JSON output into $dir/<name>.json and fails without printing
# anything of the output if it holds the access key.
call() {
  local name=$1
  shift
  local status=0
  "$rmv" -o json "$@" >"$dir/$name.json" 2>"$dir/$name.err" || status=$?
  if grep -qF -- "$RMV_ACCESS_ID" "$dir/$name.json" "$dir/$name.err"; then
    echo "::error::the output of $name holds the access key"
    exit 1
  fi
  if [[ $status -ne 0 ]]; then
    # The error has a status like rate_limited and no data of the API.
    echo "::error::$name failed: $(jq -r '.status' "$dir/$name.err" 2>/dev/null || echo unknown)"
    exit 1
  fi
}

# Checks the JSON filter on the output of a call and prints the count.
check() {
  local name=$1 filter=$2 count
  count=$(jq -e "$filter" "$dir/$name.json") || {
    echo "::error::$name: unexpected result"
    exit 1
  }
  echo "$name: ok ($count)"
}

call stops stops "Frankfurt Hauptwache" --count 3
check stops '.stops | length | select(. > 0)'

call departures departures "$HAUPTBAHNHOF" --count 3
check departures '.departures | length | select(. > 0)'

call arrivals departures "$HAUPTWACHE" --count 3 --arrivals
check arrivals '.departures | length | select(. > 0)'

trip_id=$(jq -r '.departures[0].trip_id' "$dir/departures.json")
call journey journey "$trip_id"
check journey '.stops | length | select(. > 1)'

call trip trip "$HAUPTBAHNHOF" "$HAUPTWACHE" --count 2
check trip '.connections | length | select(. > 0)'

token=$(jq -r '.connections[0].recheck_token // empty' "$dir/trip.json")
if [[ -z "$token" ]]; then
  echo "::error::trip: no recheck_token"
  exit 1
fi
call recheck recheck "$token"
check recheck '.connections | length | select(. == 1)'

# A newer version of the API is worth a look, but no failure.
for name in stops departures arrivals journey trip recheck; do
  if jq -e '.warnings | any(test("newer than this version"))' "$dir/$name.json" >/dev/null; then
    echo "::warning::the API answered with a version newer than rmv was tested with"
    break
  fi
done
