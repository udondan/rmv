#!/usr/bin/env bash
# Waits until www.rmv.de accepts connections. GitHub runners sometimes get no
# answer to the TCP connection for a minute or more, which would fail the
# smoke test on its first request. Tries again right away once, then backs
# off: 15, 30, 60 and 120 seconds, about five minutes in all. Each attempt is
# one HEAD request to the website, without the access key and without calling
# the API.
#
#   scripts/net-wait.sh [URL]
#
# NET_WAIT_DELAYS overrides the waits before the attempts after the first,
# NET_WAIT_TIMEOUT the seconds one attempt may take (15).
set -uo pipefail

url=${1:-https://www.rmv.de/}
read -r -a delays <<<"${NET_WAIT_DELAYS:-0 15 30 60 120}"

attempt() {
	curl -sS -I -o /dev/null --max-time "${NET_WAIT_TIMEOUT:-15}" -4 -w "%{http_code}" "$url" 2>/dev/null
}

attempts=$((${#delays[@]} + 1))
for ((i = 0; i < attempts; i++)); do
	if ((i > 0)) && ((delays[i - 1] > 0)); then
		sleep "${delays[i - 1]}"
	fi
	code=$(attempt)
	if [[ $code =~ ^[1-5][0-9][0-9]$ ]]; then
		echo "$url answered with HTTP $code (attempt $((i + 1)) of $attempts)"
		exit 0
	fi
	echo "$url did not answer (attempt $((i + 1)) of $attempts)"
done

echo "::error::$url did not answer after $attempts attempts"
exit 1
