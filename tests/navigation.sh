#!/bin/bash
set -euo pipefail
last=${1:-3}
[[ $last =~ ^[1-3]$ ]]
for ((seed=1;seed<=last;seed++)); do
    if [[ ! -s target/oracle/win$seed ]]; then
        tests/walkthroughs.sh "$last"
        break
    fi
done
cd target/oracle
goal='You successfully completed your task'
start=$SECONDS
for ((seed=1;seed<=last;seed++)); do
    report="nav$seed.json"
    ../release/invisisolver ../suspended.z3 --navigate "$goal" "win$seed" "$seed" >"$report"
    jq -e --rawfile script "win$seed" '
        ($script | split("\n") | map(select(length>0))) as $old |
        .commands as $new |
        [$old | to_entries[] | select(.value | test("(^|,)\\s*go(\\s|$)"; "i")) | .key+1] as $turns |
        ($new | type=="array" and length==($old|length)) and
        all($new[]; type=="string" and length>0 and (test("[\r\n]")|not)) and
        (.slots | type=="array") and
        ([.slots[].turn] | sort)==$turns and
        all(.slots[]; .replacement==$new[.turn-1]) and
        ($old | reduce $turns[] as $t (.; .[$t-1]=$new[$t-1]))==$new and
        $new!=$old
    ' "$report" >/dev/null
    jq -r '.commands[]' "$report" | /usr/games/dfrotz -m -p -s "$seed" ../suspended.z3 >"nav$seed.log"
    grep -Fq "$goal" "nav$seed.log"
    jq -r '.compact[]' "$report" | /usr/games/dfrotz -m -p -s "$seed" ../suspended.z3 >"compact$seed.log"
    grep -Fq "$goal" "compact$seed.log"
    ../release/invisisolver ../suspended.z3 --navigate "your ranking was 1" "win$seed" "$seed" >"best$seed.json"
    jq -r '.compact[]' "best$seed.json" | /usr/games/dfrotz -m -p -s "$seed" ../suspended.z3 >"best$seed.log"
    grep -Fq "$goal" "best$seed.log"
    grep -Fq "your ranking was 1." "best$seed.log"
    jq -rs -f ../../tests/navigation.jq "$report" "best$seed.json" >"navigation$seed.html"
    jq -r '"\(.commands|length) turns, \(.slots|length) navigation slots"' "$report"
    awk -v done="$seed" -v last="$last" -v elapsed="$((SECONDS-start))" 'BEGIN {
        printf "dfrotz %d/%d %.2f runs/s\n", done, last, done/(1+elapsed)
    }' >&2
done
