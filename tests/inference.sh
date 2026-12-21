#!/bin/bash
set -euo pipefail
stories=${1:?binary corpus}
references=${2:?reference corpus}
mkdir -p target/inference
files=("$stories"/*/*.z3)
start=$SECONDS
done_count=0
for story in "${files[@]}"; do
    seed=$(basename "$(dirname "$story")")
    dir=target/inference/$seed
    mkdir -p "$dir"
    result=$dir/$(basename "$story" .z3).json
    target/release/invisisolver "$story" --infer 'You have won' >"$result" 2>"$result.log" || { cat "$result.log"; exit 1; }
    jq -r '.commands[]' "$result" >"$result.txt"
    /usr/games/dfrotz -m -p "$story" <"$result.txt" >"$result.replay"
    grep -q 'You have won' "$result.replay"
    ((++done_count))
    printf '\rverified %s/%s in %ss' "$done_count" "${#files[@]}" "$((SECONDS-start))" >&2
done
echo >&2
for dir in "$stories"/*/; do
    seed=$(basename "$dir")
    jq -se --slurpfile ref "$references/$seed/reference.json" '
        if all(.[]; .won and .verified_steps==($ref[0].witness|length)) and (map(.model)|unique|length)==1 and (map(.commands)|unique|length)==1 and
           (.[0].model | .timer as $t | [.rules[].set[]|select(.[0]==$t)|.[1]]|max)==$ref[0].window
        then {seed:$ref[0].seed,steps:.[0].verified_steps,witness:($ref[0].witness|length),
              alternatives:(map(.verified_alternatives)|add)}
        else error("inconsistent solution length, models, commands or timer") end
    ' "target/inference/$seed"/{signal,property,attribute}.json
done
