#!/bin/bash
set -euo pipefail
if [[ ! -s target/oracle/best1.json || ! -s target/oracle/best2.json || ! -s target/oracle/best3.json ]]; then
    tests/navigation.sh
fi
cd target/oracle
goal='your ranking was 1'
start=$SECONDS
for seed in 1 2 3; do
    best="best$seed.json"
    report="order$seed.json"
    jq -er '.compact[]' "$best" >"compact$seed"
    ../release/invisisolver ../suspended.z3 --order "$goal" "compact$seed" "$seed" >"$report"
    jq -e --slurpfile best "$best" '
        $best[0] as $plan |
        $plan.compact as $old |
        .commands as $new |
        INDEX($plan.slots[]; .turn) as $legs |
        ($new | type=="array") and
        ($old|length)==($plan.retained|length) and
        ($new|sort)==($old|sort) and $new!=$old and
        all(range(0; $old|length);
            . as $i |
            $old[$i]==$new[$i] or
            ($legs[$plan.retained[$i]|tostring]==null and
             ($old[$i]|test("(^|,)\\s*(wait|z)$";"i")|not)))
    ' "$report" >/dev/null
    jq -r -f ../../tests/ordering.jq "$report" >"order$seed.dot"
    jq -r '.commands[]' "$report" | /usr/games/dfrotz -m -p -s "$seed" ../suspended.z3 >"order$seed.log"
    grep -Fq 'You successfully completed your task' "order$seed.log"
    grep -Fq "$goal." "order$seed.log"
    awk -v done="$seed" -v elapsed="$((SECONDS-start))" 'BEGIN {
        printf "dfrotz rank 1, %d/3 verified, %.2f runs/s\n", done, done/(1+elapsed)
    }' >&2
done
