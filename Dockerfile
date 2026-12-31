FROM rust:slim-bookworm AS tools
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl git inform6-compiler \
    && rm -rf /var/lib/apt/lists/*
RUN rustup component add llvm-tools-preview rustfmt clippy \
    && cargo install --locked cargo-llvm-cov

FROM tools AS dependencies
WORKDIR /solver
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && touch src/main.rs && cargo fetch --locked

FROM dependencies AS source
COPY tests/ tests/
RUN tests/fixtures.sh
COPY src/ src/
COPY examples/ examples/

FROM source AS rust-test
RUN cargo fmt --check && cargo clippy --locked --all-targets -- -D warnings
RUN cargo llvm-cov --release --locked --fail-under-lines 85 -- --include-ignored

FROM source AS binary
RUN cargo build --release --locked

FROM python:3.15-slim-bookworm AS study-dependencies
WORKDIR /solver
COPY requirements*.txt ./
RUN pip install --no-cache-dir --only-binary=pystoneburner -r requirements-dev.txt && stoneburner --help

FROM study-dependencies AS playback
COPY tests/infocom.toml tests/
RUN fixturecache fetch tests/infocom.toml
COPY --from=binary /solver/target/release/invisisolver target/release/
COPY --from=binary /solver/target/zork1.z3 target/
COPY pyproject.toml ./
COPY tools/stories.py tools/test_scripts.py tools/
COPY tests/scripts/ tests/scripts/
COPY tests/oracles/ tests/oracles/
RUN RAYON_NUM_THREADS=1 pytest -n auto --dist=worksteal --durations=5 -rs tools/test_scripts.py

FROM study-dependencies AS test
ENV OMP_NUM_THREADS=2 MKL_NUM_THREADS=2 OPENBLAS_NUM_THREADS=2
COPY pyproject.toml ./
COPY tools/ tools/
RUN black --check tools && pylint tools && pysayme check --behaviour
COPY --from=binary /solver/target/release/invisisolver target/release/
COPY --from=binary /solver/target/*.z3 target/
COPY tests/study.json tests/study-stories.json tests/study-discovery.json tests/
COPY tests/oracles/zork1.json tests/oracles/
COPY tests/plans/house.json tests/plans/
COPY tests/scripts/zork1.rhai tests/scripts/
RUN pytest -p no:pysayme -n auto --dist=worksteal --ignore=tools/test_scripts.py --cov=tools.study --cov=tools.survey --cov=tools.premise --cov=tools.progress --cov=tools/offline --cov-fail-under=86
