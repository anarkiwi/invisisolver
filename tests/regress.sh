#!/bin/bash
set -euo pipefail
if [[ ! -s target/oracle/policy.json ]] ||
    ! jq -e '.seed==1 and all(.commands[]; length>0)' target/oracle/policy.json >/dev/null; then
    tests/selection.sh 1
fi
cd target/oracle
goal='your ranking was 1'
start=$SECONDS
solver=$(realpath ../release/invisisolver)
story=$(realpath ../suspended.z3)
progress() {
    awk -v step="$1" -v elapsed="$((SECONDS-start))" 'BEGIN {
        printf "regression %d/4, %.2f stages/s\n", step, step/(1+elapsed)
    }' >&2
}
jq -er '.commands[]' policy.json >train
"$solver" "$story" --learn-actions "$goal" train 1 >operators.json
jq -e 'select(.rules|type=="array" and length>0) | .rules |= reverse' operators.json >model.json
progress 1
model=$(realpath model.json)
sandbox=$(mktemp -d "$PWD/regress.XXXXXXXX")
trap 'rmdir "$sandbox"' EXIT
(
    cd "$sandbox"
    "$solver" "$story" --regress "$goal" "$model" 1
) >result.json
jq -e '.rules>(.relevant|length) and (.commands | type=="array" and length>0 and
    all(.[]; type=="string" and length>0 and (test("[\r\n]")|not)))' result.json >/dev/null
progress 2
jq -r '.commands[]' result.json | /usr/games/dfrotz -m -p -s 1 "$story" >result.log
grep -Fq 'You successfully completed your task' result.log
grep -Fq "$goal." result.log
jq -e --rawfile script train '
    ($script | split("\n") | map(select(length>0))) as $old |
    .commands as $new |
    {train:($old|length), result:($new|length),
     changed:[range(0; [($old|length),($new|length)]|max) |
        select($old[.]!=$new[.]) | .+1]} | select(.changed|length>0)' result.json
progress 3
check_object_goal() {
    local name=$1 predicate=$2
    (cd "$sandbox"; "$solver" "$story" --regress "$predicate" "$model" 1) >"$name.json"
    jq -e '(.relevant|length)<.rules' "$name.json" >/dev/null
    {
        jq -r '.commands[]' "$name.json"
        printf '%s\n' "${@:3}"
    } | /usr/games/dfrotz -m -p -s 1 "$story" >"$name.log"
}
check_object_goal locations 'in=Poet:Weather Monitors;Iris:Main Supply Room' poet,look iris,look
grep -Fq 'Internal map reference -- Weather Monitors' locations.log
grep -Fq 'Internal map reference -- Main Supply Room' locations.log
jq -e --rawfile train train '.commands - ($train|split("\n"))|length>0' locations.json >/dev/null
check_object_goal camera 'in=camera:Poet' poet,inventory
grep -Fq 'A sender' camera.log
check_object_goal fuse 'in=FUSE:Iris' iris,inventory
grep -Fq 'A glass fuse' fuse.log
progress 4
