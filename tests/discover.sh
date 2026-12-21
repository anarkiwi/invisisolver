#!/bin/bash
set -euo pipefail
if [[ ! -s target/suspended.z3 ]]; then tests/fixtures.sh; fi
solver=$(realpath target/release/invisisolver)
story=$(realpath "${1:-target/suspended.z3}")
mkdir -p "${2:-target/discovery}"
cd "${2:-target/discovery}"
sandbox=$(mktemp -d "$PWD/empty.XXXXXXXX")
trap 'rmdir "$sandbox"' EXIT
start=$SECONDS
progress() {
    awk -v done="$1" -v elapsed="$((SECONDS-start))" 'BEGIN {
        printf "discovery %d/4, %.2f stages/s\n", done, done/(1+elapsed)
    }' >&2
}
(cd "$sandbox"; "$solver" "$story" --discover 1) >model.json
model=$(realpath model.json)
progress 1
verify_goal() {
    local name=$1 goal=$2
    shift 2
    (cd "$sandbox"; "$solver" "$story" --regress "$goal" "$model" 1) >"$name.json"
    jq -e '.commands | type=="array" and length>0 and
        all(.[]; type=="string" and length>0 and (test("[\r\n]")|not))' "$name.json" >/dev/null
    {
        jq -r '.commands[]' "$name.json"
        printf '%s\n' "$@"
    } | /usr/games/dfrotz -m -p -s 1 "$story" >"$name.log"
}
verify_goal brains 'in=tres:Poet;quart:Sensa' poet,inventory sensa,inventory
grep -Fxq '  A brain tres' brains.log
grep -Fxq '  A seized device' brains.log
progress 2
verify_goal locations 'in=Poet:Weather Monitors;Iris:Main Supply Room' poet,look iris,look
grep -Fq 'Internal map reference -- Weather Monitors' locations.log
grep -Fq 'Internal map reference -- Main Supply Room' locations.log
progress 3
verify_goal camera 'in=camera:Poet' poet,inventory
grep -Fq 'A sender' camera.log
progress 4
