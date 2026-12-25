FROM rust:slim-bookworm AS tools
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl git inform6-compiler frotz z3 \
    && rm -rf /var/lib/apt/lists/*
RUN rustup component add llvm-tools-preview rustfmt clippy \
    && cargo install --locked cargo-llvm-cov

FROM tools AS dependencies
WORKDIR /solver
COPY prepare.sh vm.patch ./
RUN ./prepare.sh
COPY vm/ vm/
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && touch src/main.rs && cargo fetch --locked

FROM dependencies AS source
COPY tests/ tests/
RUN tests/fixtures.sh
COPY src/ src/

FROM source AS rust-test
RUN cargo fmt --check && cargo clippy --locked --all-targets -- -D warnings
RUN cargo llvm-cov --release --locked --ignore-filename-regex '/\.deps/' --fail-under-lines 85.01 -- --include-ignored

FROM source AS binary
RUN cargo run --release --locked -- target/zork1.z3 "The Troll Room" 11 1 --iw --zil --deps

FROM python:3.15-slim-bookworm AS study-dependencies
WORKDIR /solver
COPY requirements*.txt ./
RUN pip install --no-cache-dir --only-binary=pystoneburner -r requirements-dev.txt && stoneburner --help

FROM study-dependencies AS playback
RUN apt-get update && apt-get install -y --no-install-recommends frotz && rm -rf /var/lib/apt/lists/*
COPY tests/infocom.toml tests/
RUN fixturecache fetch tests/infocom.toml
COPY --from=binary /solver/target/release/invisisolver target/release/
COPY --from=binary /solver/target/zork1.z3 target/
COPY pyproject.toml ./
COPY tools/__init__.py tools/stories.py tools/frotz.py tools/test_frotz.py tools/test_scripts.py tools/
COPY tests/replays/ tests/replays/
COPY tests/scripts/ tests/scripts/
ENV RAYON_NUM_THREADS=1 PYTEST_ADDOPTS="-n auto --dist=worksteal --durations=5 -rs"

FROM playback AS playback-declared
RUN pytest tools/test_scripts.py tools/test_frotz.py -k "not any_allowed_order and not constraints_matter"

FROM playback AS playback-shuffled
RUN pytest tools/test_scripts.py -k any_allowed_order

FROM playback AS playback-reversed
RUN pytest tools/test_scripts.py -k constraints_matter

FROM study-dependencies AS test
ENV OMP_NUM_THREADS=2 MKL_NUM_THREADS=2 OPENBLAS_NUM_THREADS=2
COPY pyproject.toml ./
COPY tools/ tools/
RUN black --check tools && pylint tools && pysayme check --behaviour
COPY --from=binary /solver/target/release/invisisolver target/release/
COPY --from=binary /solver/target/*.z3 target/
COPY tests/study*.json tests/infocom.* tests/zil.toml tests/
COPY tests/oracles/ tests/oracles/
COPY tests/relations/ tests/relations/
RUN pytest -n auto --dist=worksteal --ignore=tools/test_scripts.py --ignore=tools/test_frotz.py --cov=tools.study --cov=tools.inventory --cov=tools.zil --cov=tools.zil_ablation --cov=tools.model --cov=tools.world --cov=tools.transitions --cov=tools.domains --cov=tools.flow --cov=tools.dispatch --cov=tools.why --cov=tools.symbolic --cov=tools.symbolic_memory --cov=tools.relations --cov=tools.suspended --cov=tools.exchange --cov=tools.ablation --cov=tools.repair_study --cov=tools.panel --cov=tools.routes --cov=tools.endings --cov-fail-under=86
