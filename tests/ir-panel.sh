#!/bin/bash
set -euo pipefail
umask 077
dir=target/ablation
out=${1:?provide a study directory}
mkdir -p "$out"
tests/zork1-win.sh
tests/planetfall-win.sh
if [[ ! -s target/oracle/physical.json ]]; then tests/suspended-ir.sh; fi
head -n 387 "$dir/zork1.win" >"$dir/zork1.prefix"
head -n 329 "$dir/planetfall.win" >"$dir/planetfall.prefix"
for game in zork1 planetfall; do
    python -m tools.repair_study "$out/$game" --story "target/$game.z3" \
        --model "$dir/$game.prefix" --control "$dir/$game.win" >"$out/$game.json"
done
python -m tools.repair_study "$out/suspended" --joint >"$out/suspended.json"
for game in zork1 planetfall suspended; do
    jq -e '.arms.recover, .measurements.recover' "$out/$game.json"
    jq -e 'all(.measurements.recover[]; .solved == [1,1])' "$out/$game.json" >/dev/null
done
