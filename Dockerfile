FROM rust:slim-trixie AS dependencies
RUN apt-get update && apt-get install -y --no-install-recommends git ca-certificates build-essential inform6-compiler z3 && rm -rf /var/lib/apt/lists/*
RUN rustup component add clippy rustfmt
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && touch src/lib.rs && cargo fetch --locked && rm src/lib.rs

FROM dependencies AS test
COPY src src
COPY tests tests
RUN --network=none cargo fmt --all --check && cargo clippy --locked --all-targets -- -D warnings && cargo test --locked
