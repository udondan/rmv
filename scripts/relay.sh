#!/usr/bin/env bash
# Sends the connections of the runner to www.rmv.de through a relay, for when
# the runner can't reach it directly. A Cloudflare Access TCP tunnel listens
# on 127.0.0.1:443 and /etc/hosts points www.rmv.de there, so rmv and curl
# keep their URLs. TLS still runs between the runner and www.rmv.de: the relay
# only passes the bytes on and never sees the access key or the answers.
#
#   scripts/relay.sh
#
# Needs RELAY_HOST, RELAY_ID and RELAY_SECRET (secrets of the environment
# rmv-live) and sudo. It prints nothing of them and fails if the relay doesn't
# answer. cloudflared is pinned with its SHA256 from the release notes:
# update both together.
set -euo pipefail

version=2026.12.0
sha256=55a73f40dfac9bee4a3bde83d8e8ff9364ba35816c4921adca949dc4fb9ba3ef

for var in RELAY_HOST RELAY_ID RELAY_SECRET; do
	if [[ -z ${!var:-} ]]; then
		echo "::error::$var is not set"
		exit 1
	fi
done

dir=$(mktemp -d)
bin="$dir/cloudflared"
curl -fsSL --retry 3 --max-time 120 -o "$bin" \
	"https://github.com/cloudflare/cloudflared/releases/download/$version/cloudflared-linux-amd64"
echo "$sha256  $bin" | sha256sum --check --quiet
chmod +x "$bin"

# Port 443 needs root. The token goes through the environment, not the command
# line. The output stays in a file of the runner user: it names the relay.
export TUNNEL_SERVICE_TOKEN_ID=$RELAY_ID TUNNEL_SERVICE_TOKEN_SECRET=$RELAY_SECRET
# shellcheck disable=SC2024
sudo --preserve-env=TUNNEL_SERVICE_TOKEN_ID,TUNNEL_SERVICE_TOKEN_SECRET \
	setsid "$bin" access tcp --hostname "$RELAY_HOST" --url 127.0.0.1:443 \
	>"$dir/cloudflared.log" 2>&1 </dev/null &
echo "127.0.0.1 www.rmv.de" | sudo tee -a /etc/hosts >/dev/null

if ! NET_WAIT_DELAYS="1 2 5 10" scripts/net-wait.sh; then
	echo "::error::The relay did not answer either"
	exit 1
fi
echo "::notice::www.rmv.de is reached through the relay"
