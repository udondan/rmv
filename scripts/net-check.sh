#!/usr/bin/env bash
# Shows how the runner reaches www.rmv.de: the addresses DNS returns, and for
# IPv4 and IPv6 the time for the lookup, the connection and TLS. It sends one
# HEAD request to the website per address family, without the access key and
# without calling the API, and never fails, so it can run before and after the
# live smoke test to tell a hanging connection apart from a slow API.
#
#   scripts/net-check.sh
set -uo pipefail

host=www.rmv.de

start=$(date +%s.%N)
addresses=$(timeout 15 getent ahosts "$host" | awk '{ print $1 }' | sort -u)
echo "DNS for $host, $(awk -v a="$start" -v b="$(date +%s.%N)" 'BEGIN { printf "%.3f", b - a }')s:"
while read -r address; do
  echo "  $address"
done <<<"${addresses:-no answer}"

for family in 4 6; do
  curl -sS -I -o /dev/null --max-time 15 "-$family" \
    -w "IPv$family: %{remote_ip}, lookup %{time_namelookup}s, connect %{time_connect}s, TLS %{time_appconnect}s, total %{time_total}s, HTTP %{http_code}\n" \
    "https://$host/" 2>&1 || echo "IPv$family: failed"
done
