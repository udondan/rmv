#!/usr/bin/env bash
# Runs cargo with the latest stable Rust of rustup first in PATH, like CI,
# where there is rustup. A packaged toolchain, like Homebrew's, can be older
# and miss new lints. `rustup run` does not put the toolchain first in PATH,
# so cargo would still run clippy and rustfmt of such a toolchain. Hence the
# PATH. The mise cargo tasks call cargo through here.
set -euo pipefail

if command -v rustup >/dev/null; then
    toolchain=$(dirname "$(rustup which --toolchain stable cargo)")
    PATH="$toolchain:$PATH"
fi

exec "${CARGO:-cargo}" "$@"
