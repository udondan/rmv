# The latest stable Rust of rustup, like CI, where there is rustup. A
# packaged toolchain, like Homebrew's, can be older and miss new lints.
# `rustup run` does not put the toolchain first in PATH, so cargo would still
# run clippy and rustfmt of such a toolchain. Hence the PATH.
TOOLCHAIN := $(if $(shell command -v rustup),$(shell dirname "$$(rustup which --toolchain stable cargo)"))
ifneq ($(TOOLCHAIN),)
export PATH := $(TOOLCHAIN):$(PATH)
endif
CARGO ?= cargo

.PHONY: build test lint coverage hooks live live-latest

build:
	@$(CARGO) build --locked --workspace

test:
	@$(CARGO) test --locked --workspace --all-features

lint:
	@$(CARGO) fmt --all -- --check
	@$(CARGO) clippy --locked --workspace --all-targets -- -D warnings
	@$(CARGO) clippy --locked --workspace --all-targets --all-features -- -D warnings

# A few requests against the real RMV API, with the access key in
# RMV_ACCESS_ID: production, and the newest version of the API. Each run
# counts against the quota of the key.
live:
	@$(CARGO) build --locked -p rmv
	@scripts/live-smoke.sh target/debug/rmv

live-latest:
	@$(CARGO) build --locked -p rmv
	@scripts/live-smoke.sh target/debug/rmv https://www.rmv.de/hapi/latest/

# Checks that the tests cover every line changed against origin/main, like
# the patch status of Codecov.
coverage:
	@.githooks/pre-push

# Links the hooks into the repository's hooks directory, which all worktrees
# share. The links point to the main checkout's copies of the scripts.
hooks:
	@hooks="$$(git rev-parse --path-format=absolute --git-common-dir)/hooks" && \
		mkdir -p "$$hooks" && \
		for hook in pre-commit pre-push; do \
			ln -sf "../../.githooks/$$hook" "$$hooks/$$hook" && \
			echo "installed $$hooks/$$hook"; \
		done
