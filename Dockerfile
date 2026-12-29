FROM rust:1-alpine AS build
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN cargo build --release --locked

FROM scratch
COPY --from=build /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt
COPY --from=build /app/target/release/pocketwatch /pocketwatch
# Unraid's "nobody" user, which owns the folders Unraid creates in appdata.
USER 99:100
VOLUME /data
ENTRYPOINT ["/pocketwatch"]
