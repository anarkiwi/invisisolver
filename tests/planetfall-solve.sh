#!/bin/bash
set -euo pipefail
source tests/planetfall-fixture.sh
out=target/planetfall-solve
mkdir -p "$out"
if (($# == 0)); then set -- 1; fi
index=0
for seed in "$@"; do
    [[ $seed =~ ^[1-9][0-9]*$ ]] || { echo "Expected a positive seed" >&2; exit 1; }
    index=$((index+1))
    printf 'Planetfall %d/%d, seed %s\n' "$index" "$#" "$seed" >&2
    start=$(date +%s%N)
    run=$out/seed-$seed
    target/release/invisisolver "$story" --planetfall "$source_file" "$seed" >"$run.json"
    jq -er --argjson seed "$seed" '
        select(.seed == $seed and .solved == true and .score == 80
               and .repairs == [true,true,true])
        | .commands | select(type == "array" and length > 0)
        | select(all(.[]; type == "string" and length > 0 and (test("[\r\n]") | not)))
        | .[]
    ' "$run.json" >"$run.commands"
    verify_planetfall "$seed" "$run.commands" "$run.log"
    awk -v elapsed="$(($(date +%s%N)-start))" 'END {
        printf "Promotion verified in dfrotz, 80/80, %d commands, %.2f/s\n", NR, NR*1e9/elapsed
    }' "$run.commands" >&2
done
