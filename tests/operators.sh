#!/bin/bash
set -euo pipefail
umask 077
options=()
if [[ ${1:-} == --objects ]]; then options+=(--objects); shift; fi
panel=${1:?provide a completed IR panel directory}
out=${2:?provide a separate operator study directory}
shift 2
if (($# == 0)); then set -- zork1 planetfall suspended; fi
mkdir -p "$out"
for game; do
    python -m tools.operator_study "${options[@]}" "$out/$game" "target/$game.z3" \
        "$panel/$game/recover.rules" "$panel/$game/recover/evidence.json" \
        | tee "$out/$game.json"
done
