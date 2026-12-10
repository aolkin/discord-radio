ARG BUN_VERSION=1.4.5

FROM --platform=$BUILDPLATFORM oven/bun:${BUN_VERSION} AS web
WORKDIR /src
COPY package.json bun.lock ./
RUN --mount=type=cache,target=/root/.bun/install/cache \
    bun install --frozen-lockfile --backend=copyfile
COPY vite.config.js vite.config.js
COPY portal portal
RUN bunx --bun vite build

FROM rust:1.100-bookworm AS build
RUN apt-get update \
    && apt-get install -y --no-install-recommends cmake \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates/field-trait/Cargo.toml crates/field-trait/Cargo.toml
# Build dependencies against stub sources so this layer is reused until Cargo.toml or Cargo.lock changes.
RUN mkdir -p src crates/field-trait/src \
    && echo 'fn main() {}' > src/main.rs \
    && echo 'fn main() {}' > build.rs \
    && touch crates/field-trait/src/lib.rs \
    && cargo build --release --locked
ARG GITHUB_RUN_NUMBER=dev
ARG GITHUB_SHA=unknown
COPY build.rs build.rs
COPY src src
COPY crates crates
COPY --from=web /src/portal/dist portal/dist
RUN touch build.rs src/main.rs crates/field-trait/src/lib.rs \
    && cargo build --release --locked

# The binary links glibc dynamically, so the runtime image needs a glibc base. TLS uses bundled root certificates, so no CA store is installed.
FROM debian:bookworm-slim
RUN useradd --system --uid 10001 --home-dir /app radio \
    && mkdir -p /data/content /data/state /data/cache \
    && chown -R radio:radio /data
COPY --from=build /src/target/release/radio-bot /usr/local/bin/radio-bot
ENV STATE_STORE_PATH=/data/state \
    FILE_CACHE_DIR=/data/cache
USER radio
WORKDIR /app
EXPOSE 3000
ENTRYPOINT ["radio-bot", "/data/content"]
