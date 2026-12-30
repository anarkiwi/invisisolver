#!/bin/bash
# Generate plans and judge just their inputs in a separate process.
set -euo pipefail
umask 077
stories=${1:?usage: tests/solve.sh STORIES IR OUTPUT [SEED ...]}
ir=${2:?missing IR directory}
out=${3:?missing results directory}
shift 3
if (( !$# )); then set -- {1..10}; fi
solver=${SOLVER:-target/release/invisisolver}
mkdir -p "$out"
domains=(tests/domains/*.json)
total=$(($# * ${#domains[@]}))
done_count=0
for seed in "$@"; do
    for domain in "${domains[@]}"; do
        name=${domain##*/}
        game=${name%.json}
        oracle=tests/oracles/$name
        prefix=$out/$game-$seed
        echo "[$((++done_count))/$total +${SECONDS}s] $game seed $seed" >&2
        "$solver" "$stories/$game" --solve "$ir/$name" "$oracle" "$domain" 600 "$seed" 50000 >"$prefix.json"
        jq -e '{seed, inputs}' "$prefix.json" | "$solver" "$stories/$game" --oracle "$oracle" - >"$prefix.verdict.json"
        jq -e --slurpfile fresh "$prefix.verdict.json" '.blocked == null and .passed and .verdict == $fresh[0]' "$prefix.json" >/dev/null
        jq -r --arg game "$game" '[$game, .seed, (.inputs|length), .executed, (.verdict.met_at|length), .passed] | @tsv' "$prefix.json"
    done
done
