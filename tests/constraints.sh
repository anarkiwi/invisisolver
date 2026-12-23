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
    if [[ $g == suspended ]]; then
        python - >"$model" <<'PYTHON'
import json
from pathlib import Path
from types import SimpleNamespace
from tools.repair_study import prepare

args = SimpleNamespace(solver=Path("target/release/invisisolver"),
                       story=Path("target/suspended.z3"),
                       model=Path("target/oracle/physical.json"), joint=True)
print(json.dumps(prepare(args)["recover"][0]))
PYTHON
    else
        cp "$panel/$g/recover.rules" "$model"
    fi
    python -m tools.interventions "$story" "$model" "$evidence" "$out/$g.relaxed" >"$out/$g.pairs"
    python -m tools.constraint_study "$out/$g" "$story" "$model" --pairs "$out/$g.pairs" >"$out/$g.summary"
    jq '.arms, .measurements.recover' "$out/$g.summary"
done
