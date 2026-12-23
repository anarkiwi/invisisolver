#!/bin/bash
set -euo pipefail
umask 077
base=${1:?provide a constraint study directory}
game=${2:?provide a game name}
dir="$base/isolated/$game"
mkdir -p "$dir"
jq -c '.[] | select(.won and .consistent)' "$base/$game.pairs" >"$dir/cases"
total=$(wc -l <"$dir/cases")
index=0
reports=()
start=$SECONDS
while read -r row; do
    name=$(jq -r '"\(.from)-\(.to)"' <<<"$row")
    jq -s . <<<"$row" >"$dir/$name.pairs"
    python -m tools.constraint_study "$dir/$name" "target/$game.z3" "$base/$game.json" \
        --pairs "$dir/$name.pairs" >"$dir/$name.summary"
    jq -c --arg pair "$name" '{pair:$pair, decision:.arms.recover.decision, trials:.measurements.recover["seed-1"].executed}' "$dir/$name.summary"
    reports+=("$dir/$name.summary")
    index=$((index+1))
    awk -v i="$index" -v n="$total" -v t="$((SECONDS-start))" 'BEGIN {
        printf "tested %d/%d, %.2f pairs/s\n",i,n,i/(1+t)
    }' >&2
done <"$dir/cases"
if ((total > 0)); then
    for report in "${reports[@]}"; do
        if jq -e '.arms.recover.decision=="nominate"' "$report" >/dev/null; then
            jq '.[]' "${report%.summary}.pairs"
        fi
    done | jq -s 'sort_by("\(.from)-\(.to)")' >"$dir/nominated.json"
    if jq -e 'length>0' "$dir/nominated.json" >/dev/null; then
        python -m tools.constraint_study "$dir/combined" "target/$game.z3" "$base/$game.json" \
            --pairs "$dir/nominated.json" >"$dir/combined.json"
    fi
fi
