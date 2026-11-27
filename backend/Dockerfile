FROM rust:1-bookworm AS build
RUN apt-get update && apt-get install -y --no-install-recommends pkg-config libsqlite3-dev && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY Cargo.toml ./
# After committing Cargo.lock, add: COPY Cargo.lock ./
# Then use: RUN cargo build --release --locked
COPY migrations/ migrations/
COPY src/ src/
RUN cargo build --release
FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates libsqlite3-0 && rm -rf /var/lib/apt/lists/*
RUN useradd -r -u 10001 threeapes && mkdir -p /data && chown threeapes:threeapes /data
WORKDIR /app
COPY --from=build /app/target/release/threeapes-router /usr/local/bin/threeapes-router
USER threeapes
ENV BIND_ADDRESS=0.0.0.0:8080 SQLITE_PATH=/data/3apes.db
EXPOSE 8080
CMD ["threeapes-router"]
