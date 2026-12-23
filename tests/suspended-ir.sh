#!/bin/bash
set -euo pipefail
umask 077
dir=target/oracle
if [[ ! -s $dir/policy.json ]]; then tests/selection.sh 1; fi
jq -er 'select(.seed==1) | .commands[]' "$dir/policy.json" >"$dir/train"
target/release/invisisolver target/suspended.z3 --learn-actions 'your ranking was 1' "$dir/train" 1 >"$dir/operators.json"
python -m tools.suspended "$dir/operators.json" --prune >"$dir/physical.json"
jq -e 'all(.rules[]; (.goal|not) and (.cmd|test("circle";"i")|not))' "$dir/physical.json" >/dev/null
seeds=(1 2 3 42)
start=$SECONDS
for i in "${!seeds[@]}"; do
    seed=${seeds[i]}
    report=$dir/irwin$seed
    python -m tools.suspended "$dir/physical.json" --seed "$seed" >"$report.json"
    jq -er '.commands[]' "$report.json" | /usr/games/dfrotz -m -p -s "$seed" target/suspended.z3 >"$report.log"
    grep -Fq 'You successfully completed your task' "$report.log"
    grep -Fq 'your ranking was 1.' "$report.log"
    awk -v seed="$seed" -v done="$((i+1))" -v total="${#seeds[@]}" -v elapsed="$((SECONDS-start))" 'BEGIN {
        printf "rank one on seed %d, %d/%d verified, %.2f runs/s\n", seed, done, total, done/(1+elapsed)
    }' >&2
done
jq -es 'map(.commands[-2:] | sort) | unique | length > 1' "$dir"/irwin{1,2,3,42}.json >/dev/null
