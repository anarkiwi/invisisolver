#!/bin/bash
set -euo pipefail
if [[ ! -s target/oracle/win1 ]]; then tests/walkthroughs.sh; fi
cd target/oracle
../release/invisisolver ../suspended.z3 --fuzz 'You successfully completed your task' win1 >schedules.json
jq '.outcomes' schedules.json
verify_schedule() {
    local a=$1 b=$2 expected=$3 retry=${4:-0} result
    result=$(
        awk -v expected="$expected" -v retry="$retry" -v a="$a" -v b="$b" '{line[NR]=$0} END {
            for(i=1;i<=NR;i++)print line[i==a?b:i==b?a:i]
            if(retry) print line[retry]
            if(!retry && expected!="win") for(i=1;i<=NR;i++)print "wait"
        }' win1 | /usr/games/dfrotz -m -p -s 1 ../suspended.z3 2>/dev/null
    )
    if [[ $result == *'You successfully completed your task'* ]]; then
        [[ $expected == win ]]
        [[ $result =~ ranking\ was\ ([0-9]+) ]]
        echo "$a $b win ${BASH_REMATCH[1]}"
    else
        [[ $expected != win ]]
        if [[ $result == *'you fade from existence'* ]]; then
            echo "$a $b death"
        else
            echo "$a $b unresolved"
        fi
    fi
}
export -f verify_schedule
jq -r '.swaps[]|.[0:3]|@tsv' schedules.json |
    xargs -P "${RAYON_NUM_THREADS:-2}" -n3 bash -euo pipefail -c 'verify_schedule "$@"' _ |
    awk -v total="$(jq '.swaps|length' schedules.json)" 'BEGIN {start=systime()}
    {print; if (NR==total || NR%100==0) printf "dfrotz %d/%d %.1f runs/s\n", NR,total,NR/(1+systime()-start) >"/dev/stderr"}
    END{if(NR!=total)exit 1}' >replays.txt
cut -d' ' -f3- replays.txt | sort | uniq -c

jq -r '.retries[]|[.[0],.[1],"win",.[2]]|@tsv' schedules.json |
    xargs -r -P "${RAYON_NUM_THREADS:-2}" -n4 bash -euo pipefail -c 'verify_schedule "$@"' _ >retries.txt
test "$(wc -l <retries.txt)" -eq "$(jq '.retries|length' schedules.json)"
../release/invisisolver ../suspended.z3 --fuzz 'your ranking was 1' win1 >rank.json
jq '.outcomes' rank.json
{
    cat ../../tests/fuzz.html
    echo '<script>show('
    jq -c 'del(.graph.fields[].name)' schedules.json
    echo ','
    jq -Rn '[inputs|split(" ")|select(.[2]=="win")|{key:(.[0]+" "+.[1]),value:(.[3]|tonumber)}]|from_entries' replays.txt
    echo ')</script>'
} >schedules.html
