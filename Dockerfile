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

FROM dependencies AS rust-test
COPY tests/ tests/
RUN tests/fixtures.sh
COPY src/ src/
RUN cargo fmt --check && cargo clippy --locked --all-targets -- -D warnings
RUN cargo llvm-cov --release --locked --ignore-filename-regex '/\.deps/' --fail-under-lines 85.01 -- --include-ignored
RUN cargo run --release --locked -- target/zork1.z3 "The Troll Room" 11 1 --iw --zil --deps

FROM python:3.12-slim-bookworm AS study-dependencies
WORKDIR /solver
COPY requirements*.txt ./
RUN pip install --no-cache-dir --only-binary=pystoneburner -r requirements-dev.txt && stoneburner --help

FROM study-dependencies AS test
RUN apt-get update && apt-get install -y --no-install-recommends frotz && rm -rf /var/lib/apt/lists/*
COPY --from=rust-test /solver/target/oracle/planetfall.step1 target/oracle/
ENV OMP_NUM_THREADS=2 MKL_NUM_THREADS=2 OPENBLAS_NUM_THREADS=2
COPY pyproject.toml ./
COPY tools/ tools/
COPY src/ir/word.rules src/ir/
RUN black --check tools && pylint tools && pysayme check --behaviour
COPY --from=rust-test /solver/target/release/invisisolver target/release/
COPY --from=rust-test /solver/target/*.z3 target/
COPY tests/study*.json tests/infocom.* tests/zil.toml tests/
COPY tests/oracles/ tests/oracles/
COPY tests/relations/ tests/relations/
COPY tests/puzzles/ tests/puzzles/
RUN pytest -n auto --dist=worksteal --cov=tools.study --cov=tools.regress_bench --cov=tools.inventory --cov=tools.zil --cov=tools.zil_ablation --cov=tools.model --cov=tools.world --cov=tools.transitions --cov=tools.domains --cov=tools.flow --cov=tools.dispatch --cov=tools.symbolic --cov=tools.symbolic_memory --cov=tools.relations --cov=tools.suspended --cov=tools.exchange --cov=tools.ablation --cov=tools.constraints --cov=tools.gaps --cov=tools.demands --cov=tools.object_repair --cov=tools.producers --cov=tools.action_model --cov=tools.action_sites --cov=tools.bindings --cov=tools.action_audit --cov=tools.action_study --cov=tools.regenerate --cov=tools.erase --cov=tools.rebuild_moves --cov=tools.erasure_study --cov=tools.turns --cov=tools.operator_study --cov=tools.constraint_study --cov=tools.interventions --cov=tools.repair_study --cov=tools.panel --cov=tools.routes --cov=tools.endings --cov=tools.victory_slice --cov=tools.passes --cov=tools.pass_audit --cov=tools.fidelity --cov=tools.invert --cov=tools.fidelity_forks --cov=tools.transition_memory --cov=tools.clock_model --cov=tools.execute_ir --cov=tools.compose --cov=tools.compose_audit --cov=tools.finite --cov=tools.finite_plan --cov=tools.finite_grammar --cov=tools.finite_audit --cov=tools.budget_input --cov=tools.budget_run --cov=tools.budget_score --cov=tools.puzzle_study --cov=tools.puzzle_ir --cov=tools.access --cov=tools.room_map --cov=tools.room_closure --cov=tools.room_history --cov=tools.planet_resources --cov=tools.planet_shuttle --cov=tools.recursive_coolant --cov=tools.recursive_hazards --cov=tools.recursive_graph --cov=tools.recursive_replay --cov=tools.recursive_search --cov=tools.task_plan --cov=tools.story_plan --cov=tools.story_win --cov=tools.story_actors --cov=tools.story_barriers --cov=tools.story_custody --cov=tools.story_collection --cov=tools.story_freight --cov=tools.story_vehicle --cov=tools.story_interlocks --cov=tools.story_interrupts --cov=tools.story_equipment --cov=tools.story_equipment_corridor --cov=tools.story_equipment_grid --cov=tools.story_equipment_vehicle --cov=tools.story_regions --cov=tools.story_cost --cov=tools.story_supplies --cov=tools.story_motion --cov=tools.story_cycle --cov=tools.story_effects --cov=tools.story_ground --cov=tools.story_calls --cov=tools.specialized_win --cov=tools.output_goal --cov=tools.story_deposit --cov=tools.story_score --cov=tools.story_goal --cov=tools.story_ops --cov=tools.story_transfer --cov=tools.robot_parts --cov=tools.story_inventory --cov=tools.story_routes --cov=tools.blind_zork1 --cov=tools.blind_zork3 --cov=tools.blind_suspended --cov=tools.blind_game --cov=tools.story_session --cov=tools.story_access --cov=tools.story_registration --cov=tools.story_device --cov=tools.story_resets --cov=tools.blind_tasks --cov=tools.story_passage --cov=tools.solution_graph --cov=tools.recursive_safety --cov=tools.joint_actor --cov=tools.joint_inventory --cov=tools.joint_motion --cov=tools.joint_plan --cov=tools.joint_remote --cov=tools.joint_replay --cov=tools.joint_slice --cov=tools.location_static --cov=tools.room_mutex --cov=tools.containment --cov=tools.stranded --cov=tools.location_ir --cov=tools.location_events --cov=tools.location_load --cov=tools.location_plan --cov=tools.evolution --cov=tools.map_audit --cov=tools.timer_input --cov=tools.time_audit --cov=tools.plan_study --cov=tools.causal_order --cov=tools.order_ir --cov=tools.route_ir --cov=tools.route_effects --cov-fail-under=86
