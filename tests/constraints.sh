#!/bin/bash
set -euo pipefail
umask 077
panel=${1:?provide the completed IR panel directory}
out=${2:?provide a separate study directory}
mkdir -p "$out"
for g in zork1 planetfall suspended; do
    story="target/$g.z3"
    evidence="$panel/$g/recover/evidence.json"
    model="$out/$g.json"
    cp "$panel/$g/recover.rules" "$model"
    python -m tools.interventions "$story" "$model" "$evidence" "$out/$g.relaxed" >"$out/$g.pairs"
    python -m tools.constraint_study "$out/$g" "$story" "$model" --pairs "$out/$g.pairs" >"$out/$g.summary"
    jq '.arms, .measurements.recover' "$out/$g.summary"
done
