FROM rust:1.99.1-trixie@sha256:931c2c0531a8b143e044f0f3914dfe802f15bb3d1955f0b657e9359327ac2ffc AS builder
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN cargo build --release -p api-server
RUN cargo install sqlx-cli --version 0.9.0 --no-default-features --features postgres,rustls

FROM debian:trixie-slim@sha256:62bd423aeee912639ca8ee681c2b762cb3e25137e0a92b20be455898a9f034ad
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --create-home rf
COPY --from=builder /app/target/release/api-server /usr/local/bin/api-server
COPY --from=builder /usr/local/cargo/bin/sqlx /usr/local/bin/sqlx
COPY migrations /app/migrations
RUN chown -R rf:rf /app
WORKDIR /app
# The API keeps no state on disk; /app holds only the migrations and any
# scratch files go to the image's world-writable /tmp.
ENV TMPDIR=/tmp
USER rf
EXPOSE 8080
CMD ["api-server"]
