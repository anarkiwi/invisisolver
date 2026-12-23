#!/bin/bash
set -euo pipefail
umask 077
if (($# != 1)); then
    echo "usage: $0 NEW_IGNORED_OUTPUT_DIR" >&2
    exit 2
fi
out=$(realpath -m -- "$1")
if [[ $out != "$PWD/"* ]] || ! git check-ignore -q -- "$out"; then
    echo "expected an ignored output directory in this worktree" >&2
    exit 2
fi
mkdir -- "$out"
solver=target/release/invisisolver
export RAYON_NUM_THREADS=2
{
    for generator in explore zil; do
        echo "target/zork1.z3 tests/oracles/planning/mail.solution leaflet restored $generator 1 1000"
        echo "target/zork1.z3 target/oracle/painting.annotated lantern cellar $generator 1 1000"
    done
    echo "target/zork1.z3 tests/oracles/planning/garlic.solution kitchen garlic explore 1 1000"
    echo "target/planetfall.z3 target/oracle/escape.annotated web water explore 1 1000"
    for seed in 1 2 3; do
        for pair in "handoff fuse" "camera fuse" "handoff camera" "red reset"; do
            echo "target/suspended.z3 target/oracle/win$seed.annotated $pair actors $seed 1000"
        done
    done
} >"$out/cases"
mapfile -t inputs < <(awk '{print $1; print $2}' "$out/cases" | sort -u)
sha256sum -- "$solver" "$0" "$out/cases" "${inputs[@]}" >"$out/hashes"
total=$(wc -l <"$out/cases")
done_count=0
while read -r story solution from to generator seed states; do
    name=$from-$to-$generator-$seed
    echo "auditing $name" >&2
    "$solver" "$story" --audit-transition "$solution" "$from" "$to" "$generator" "$seed" "$states" \
        >"$out/$name.json" 2>"$out/$name.log"
    jq -es 'length == 1 and (.[0] | type == "object")' "$out/$name.json" >/dev/null
    ((++done_count))
    awk -v i="$done_count" -v n="$total" -v t="$SECONDS" 'BEGIN {
        printf "transitions %d/%d, %.2f audits/s\n", i, n, i/(1+t)
    }' >&2
done <"$out/cases"
sha256sum -c --status "$out/hashes"
