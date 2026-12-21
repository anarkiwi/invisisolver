FROM rust:slim-bookworm AS tools
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates git inform6-compiler \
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
RUN mkdir -p target && inform6 -v3 tests/puzzle.inf target/puzzle.z3
COPY src/ src/
RUN cargo fmt --check && cargo clippy --locked --all-targets -- -D warnings
RUN cargo llvm-cov --locked --ignore-filename-regex '/\.deps/' --fail-under-lines 85.01
