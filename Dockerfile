# Runs a static rmv binary on Alpine. By default it is built from the source;
# releases pass `--build-arg BINARY=prebuilt` and copy the musl binaries of the
# release from dist/<arch>/rmv, so no Rust is compiled under emulation.
# `--build-arg PROFILE=dev` builds without optimizations, in a fraction of the
# time.
ARG BINARY=source

FROM rust:1.100-alpine@sha256:1906bb6dd3d6de828a5b0707f06fb35c1f1de4e79c3bceb0193df54e7caa6d32 AS source

# aws-lc-rs needs a C compiler and the musl headers. Alpine packages are not pinned.
# hadolint ignore=DL3018
RUN apk add --no-cache musl-dev

ARG PROFILE=release
WORKDIR /src
COPY . .
# Cargo writes the profile dev to target/debug.
RUN cargo build --profile "$PROFILE" --locked -p rmv \
    && dir=$([ "$PROFILE" = dev ] && echo debug || echo "$PROFILE") \
    && cp "target/$dir/rmv" /usr/local/bin/rmv


FROM scratch AS prebuilt
ARG TARGETARCH
COPY dist/${TARGETARCH}/rmv /usr/local/bin/rmv


# BuildKit only builds the stage that is used.
FROM ${BINARY} AS binary


FROM alpine:3.25@sha256:deacde40308b959536d03736c06b3d40e090189155a25fe244ec5c606cf9dc2e

# The dotted com.docker.* keys are what Docker Desktop reads.
# hadolint ignore=DL3048
LABEL com.docker.desktop.mcp="true"
# hadolint ignore=DL3048
LABEL com.docker.desktop.mcp.name="rmv"
# Proves to the MCP Registry that this image belongs to the entry in
# crates/rmv/server.json.
LABEL io.modelcontextprotocol.server.name="io.github.udondan/rmv"

# apk upgrade pulls fixes for Alpine packages released after the base image.
# rmv keeps no state, so the image needs no volume.
RUN apk upgrade --no-cache && adduser -D -u 10001 rmv
COPY --from=binary /usr/local/bin/rmv /usr/local/bin/rmv
USER 10001
WORKDIR /home/rmv

# The image contains no access key. It comes from RMV_ACCESS_ID at run time.
# Without it the server starts, but every tool answers access_id_missing and
# sends no request.

# `docker run udondan/rmv <command>` runs the CLI; without a command the image
# starts the MCP server on stdio, which is what the Docker MCP Toolkit and the
# MCP Registry expect.
ENTRYPOINT ["rmv"]
CMD ["mcp"]
