FROM rust:1-bookworm AS build
WORKDIR /app
ARG THREEAPES_RELEASE_SIGNER_HEX=
ENV THREEAPES_RELEASE_SIGNER_HEX=${THREEAPES_RELEASE_SIGNER_HEX}
COPY Cargo.toml Cargo.lock ./
COPY migrations ./migrations
COPY src ./src
RUN cargo build --release --locked
FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl && rm -rf /var/lib/apt/lists/* && useradd -u 10001 -M -s /usr/sbin/nologin router && mkdir /data && chown router:router /data
COPY --from=build /app/target/release/threeapes /usr/local/bin/threeapes
USER 10001:10001
ENV SQLITE_PATH=/data/3apes.db
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/threeapes"]
