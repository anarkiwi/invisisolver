#!/bin/bash
set -euo pipefail
umask 077
solver=target/release/invisisolver
dest=tests/oracles/assistance
done_count=0
compile() {
    local story=$1 source=$2 seed=$3 out=$4
    awk 'NR==FNR { at[$1]=substr($0,index($0,"@")); next }
        /^@terminal / { print at["end"]; next }
        {print}
        !/^(@|#|$)/ { if (++turn in at) print at[turn] }' \
        "$dest/$source.goals" "target/oracle/$out.solution" >"target/oracle/$out.annotated"
    "$solver" "target/$story.z3" --goal-oracles "target/oracle/$out.annotated" "$seed" |
        jq -c '.goals |= map(select(has("id")) | del(.prefix_sha256,.deletion_losses,.wait_losses,.swap_losses))' >"target/oracle/$out.named"
    if [[ ${UPDATE_FIXTURES:-0} == 1 ]]; then cp "target/oracle/$out.named" "$dest/$out.json"; fi
    diff "$dest/$out.json" "target/oracle/$out.named"
    ((++done_count))
    awk -v i="$done_count" -v t="$SECONDS" 'BEGIN {
        printf "verified %d/5 fixtures, %.2f fixtures/s\n", i, i/(1+t)
    }' >&2
}
compile zork1 painting 1 painting
compile planetfall escape 1 escape
for seed in 1 2 3; do
    compile suspended repair "$seed" "win$seed"
done
