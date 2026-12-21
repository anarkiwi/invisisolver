#!/bin/bash
set -euo pipefail
if [[ ! -s target/oracle/best1.json ]]; then tests/navigation.sh 1; fi
cd target/oracle
goal='your ranking was 1'
start=$SECONDS
last=${1:-1}
test "$last" -gt 0
jq -er '.compact[]' best1.json >demonstration
awk '
    {
        cmd=tolower($0)
        sub(/^[^,]+,[[:space:]]*/, "", cmd)
    }
    cmd ~ /^(go( |$)|wait$|z$)/ {next}
    cmd ~ /^(n|ne|e|se|s|sw|w|nw|u|d|north|northeast|east|southeast|south|southwest|west|northwest|up|down|in|out)$/ {next}
    cmd ~ /^take / && cmd !~ / and / {next}
    cmd ~ /^press [^ ]+ circle$/ {print "iris,press {object} circle"; next}
    /^both sensa and auda,/ {print; next}
    {sub(/^[^,]+,[[:space:]]*/, "*,"); print}
' demonstration | LC_ALL=C sort -u >pool

verify_selection() {
    local report=$1 seed=$2 done=$3
    jq -e --rawfile demo demonstration '
        (.commands | type=="array" and length>0) and
        all(.commands[]; type=="string" and length>0 and (test("[\r\n]")|not)) and
        .commands!=($demo | split("\n") | map(select(length>0)))
    ' "$report.json" >/dev/null
    jq -r '.commands[]' "$report.json" | /usr/games/dfrotz -m -p -s "$seed" ../suspended.z3 >"$report.log"
    grep -Fq 'You successfully completed your task' "$report.log"
    grep -Fq "$goal." "$report.log"
    awk -v done="$done" -v total="$((last+2))" -v elapsed="$((SECONDS-start))" 'BEGIN {
        printf "dfrotz rank 1, %d/%d verified, %.2f runs/s\n", done, total, done/(1+elapsed)
    }' >&2
}
../release/invisisolver ../suspended.z3 --select=pool "$goal" demonstration 1 >selected.json
verify_selection selected 1 1
jq -r '.commands[]' selected.json >selected
../release/invisisolver ../suspended.z3 --order "$goal" selected 1 >reordered.json
verify_selection reordered 1 2
if ((last==1)); then
    jq --slurpfile result reordered.json '{story,seed,commands:$result[0].commands,alternatives:[$result[0].commands[] | []]}' selected.json >policy.json
    ../release/invisisolver ../suspended.z3 --execute "$goal" policy.json >live1.json
    jq -e --slurpfile plan policy.json '.seed==1 and .commands==$plan[0].commands and .probes==(.commands|length)' live1.json >/dev/null
    verify_selection live1 1 3
    exit 0
fi
jq -e --slurpfile result reordered.json '
    $result[0] as $r | .alternatives as $choices |
    {story,alternatives,commands:$r.commands} |
    reduce $r.actions[] as $a (.;
        .alternatives[$a.assigned-1]=$choices[$a.turn-1]) |
    reduce range(0;.commands|length) as $i (.;
    if (.alternatives[$i]|length)>0 then .commands[$i]="" else . end)' selected.json >policy.json
jq -e '[.commands[]|select(.=="")]|length==2' policy.json >/dev/null
reports=()
for ((seed=1;seed<=last;seed++)); do
    ../release/invisisolver ../suspended.z3 --execute "$goal" policy.json "$seed" >"live$seed.json"
    reports+=("live$seed.json")
    verify_selection "live$seed" "$seed" "$((seed+2))"
done
jq -s '{runs:length, pairs:(map(.commands[-2:])|unique|length), min_probes:(map(.probes)|min), max_probes:(map(.probes)|max)}' \
    "${reports[@]}" >selection-summary.json
cat selection-summary.json
