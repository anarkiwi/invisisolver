#!/bin/bash
set -euo pipefail
if [[ ! -s target/oracle/win1 ]]; then tests/walkthroughs.sh 1; fi
cd target/oracle
fuzz_goal() {
    ../release/invisisolver ../suspended.z3 --fuzz "$1" win1 1 >"$2.json"
    jq -e '.outcomes' "$2.json"
}
fuzz_goal 'You successfully completed your task' schedules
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
verify_batch() {
    local rows=$1 output=$2 total
    total=$(jq -er ".$rows|length" schedules.json)
    jq -r ".$rows[] | $3 | @tsv" schedules.json |
        xargs -r -P "${RAYON_NUM_THREADS:-2}" -n4 bash -euo pipefail -c 'verify_schedule "$@"' _ |
        awk -v total="$total" 'BEGIN {start=systime()}
            {print; if (NR==total || NR%100==0) printf "dfrotz %d/%d %.1f runs/s\n", NR,total,NR/(1+systime()-start) >"/dev/stderr"}
            END{if(NR!=total)exit 1}' |
        LC_ALL=C sort -k1,1n -k2,2n >"$output"
}
verify_batch swaps replays.txt '[.[0],.[1],.[2],0]'
verify_batch retries retries.txt '[.[0],.[1],"win",.[2]]'
cut -d' ' -f3- replays.txt | sort | uniq -c
fuzz_goal 'your ranking was 1' rank
jq -Rn '[inputs|split(" ")|select(.[2]=="win")|{key:(.[0]+" "+.[1]),value:(.[3]|tonumber)}]|from_entries' replays.txt >ranks.json
jq -e --slurpfile ranks ranks.json '
    [.swaps[]|select(.[2]=="win")|.[0:2]|join(" ")] | sort ==
    ($ranks[0]|with_entries(select(.value==1))|keys)' rank.json >/dev/null
{
    cat ../../tests/fuzz.html
    echo '<script>show('
    jq -c 'del(.graph.fields[].name)' schedules.json
    echo ','
    cat ranks.json
    echo ')</script>'
} >schedules.html
