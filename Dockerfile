# syntax=docker/dockerfile:1

FROM node:26-slim AS frontend
WORKDIR /src
COPY frontend/package.json frontend/package-lock.json ./
RUN npm ci
COPY frontend/ ./
RUN npm run build

FROM rust:1.99-slim-trixie AS backend
# A C compiler, for the bundled SQLite and the TLS library.
RUN apt-get update && apt-get install -y --no-install-recommends build-essential cmake \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY backend/ ./
# The caches make rebuilds quick; they aren't part of the image, hence the copy.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked && cp target/release/bowl-scanner /bowl-scanner

FROM debian:trixie-slim
# Certificates, for connecting to the inventory.
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 bowls \
    && install -d -o bowls /data
COPY --from=backend /bowl-scanner /usr/local/bin/bowl-scanner
COPY --from=frontend /src/dist /app/frontend
ENV BOWL_ADDR=0.0.0.0:3000 \
    BOWL_DATA_DIR=/data \
    BOWL_STATIC_DIR=/app/frontend
USER bowls
# The database and photos.
VOLUME /data
EXPOSE 3000
# The server shuts down cleanly on this signal.
STOPSIGNAL SIGINT
CMD ["bowl-scanner"]
