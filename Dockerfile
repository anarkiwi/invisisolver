FROM rust:slim-bookworm AS tools
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl git inform6-compiler frotz z3 unzip mono-runtime libmono-system-core4.0-cil libmono-system-xml4.0-cil libmono-microsoft-csharp4.0-cil \
    && rm -rf /var/lib/apt/lists/*
RUN rustup component add llvm-tools-preview rustfmt clippy \
    && cargo install --locked cargo-llvm-cov

FROM tools AS dependencies
WORKDIR /solver
COPY prepare.sh vm.patch ./
RUN ./prepare.sh
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && touch src/main.rs && cargo fetch --locked

FROM dependencies AS test
COPY tests/ tests/
RUN tests/fixtures.sh
COPY src/ src/
RUN cargo fmt --check && cargo clippy --locked --all-targets -- -D warnings
RUN cargo llvm-cov --release --locked --ignore-filename-regex '/\.deps/' --fail-under-lines 85.01 -- --include-ignored
RUN cargo run --release --locked -- target/zork1.z3 "The Troll Room" 11 1 --iw --zil --deps
