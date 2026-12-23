#!/bin/bash
set -euo pipefail
umask 077
solver=$PWD/target/release/invisisolver
mkdir -p target/oracle
cd target/oracle
while read -r digest file; do
    if [[ ! -s $file ]]; then
        curl -fsSL "https://www.ifarchive.org/if-archive/infocom/hints/solutions/$file" -o "$file"
    fi
    echo "$digest  $file" | sha256sum -c -
done <<'HASHES'
02fe9e12f60b31b38cd6f0003556bb6cdfab59a1072ea3f1bb9f0e3c7a86db8e  zorkI.step1
4c0f400153c28fe8157e9a5643991971d58524cf6659d32ad6d1a5d1c75e0517  zorkII.step1
af8f58c9712d309a434a079d035321996054ff576c096dd762ba9e8754652c5a  zorkIII.step
d5ba45dda8f167875abfdc86955efdbcf1d14df46088582962d1d8b66b01a23d  planetfall.step1
e85ece91b430bba07c0a8af8689983f0c9e6d96a73beec9a303854e711947ccb  suspended.txt
HASHES
perl -0777 -ne 's/\s+/ /g; while(/"([^"]+)"/g){print lc($1),"\n"; last if ++$i==21}' zorkI.step1 >painting
perl -0777 -ne 's/\s+/ /g; s/.*? "TAKE ALL"/"TAKE ALL"/; s/ ->.*//; while(/"([^"]+)"|\[([^\]]+)\]/g){print lc($1||join("\n",split /,/,$2)),"\n"}' zorkII.step1 >ride
echo se >>ride
cat ../../tests/royal.txt >puzzle
perl -0777 -ne 's/\s+/ /g; /Royal Puzzle: (.*?) \(you have escaped/; print lc(join("\n",split /, /,$1)),"\n"' zorkIII.step >>puzzle
perl -0777 -ne 'print "wait\n"x8; s/\s+/ /g; />> (w\. get into webbing.*?)\. n\. ne\./; print join("\n",split /\. /,$1),"\n"' planetfall.step1 >escape
perl -0777 -ne 's/\s+/ /g; while(/#(\d+) ([A-Z0-9, -]+?)(?= #| [A-Z][a-z]| \()/g){die unless $1==++$i; last if $i>66; print "iris,examine front panel\niris,examine first circle\nsensa,look\n" if $i==66; print lc($2),"\n"}' suspended.txt >repair_path

measure_path() {
    local seed=${4:-1}
    { cat "${5:-$3}"; printf '\n@terminal completion %s\n' "$2"; } >"$3.solution"
    "$solver" "../$1.z3" --goal-oracles "$3.solution" "$seed" "$3" >"$3.goals.json"
    "$solver" "../$1.z3" --check-goals "$3.goals.json" "$3" >"$3.check.json"
    "$solver" "../$1.z3" --oracle "$2" "$3" "${4:-1}" >"$3.json"
    jq -c 'del(.steps)' "$3.json"
}
measure_path zork1 'in=painting:trophy case' painting
measure_path zork2 'room=Riddle Room' ride
measure_path zork3 'you exit the puzzle' puzzle
measure_path planetfall 'room=Courtyard' escape
sed -i "1i @actors" repair_path
cat >>repair_path <<'SOLUTION'
@capture reset 6 It says {}.
iris,press ${reset:0:3} circle
iris,press ${reset:3:6} circle
SOLUTION
last=${1:-3}
[[ $last =~ ^[1-3]$ ]]
for ((seed=1;seed<=last;seed++)); do
    measure_path suspended 'You successfully completed your task' "win$seed" "$seed" repair_path
    /usr/games/dfrotz -m -p -s "$seed" ../suspended.z3 <"win$seed" >"win$seed.log"
    grep -F 'You successfully completed your task' "win$seed.log"
done
jq '.goals |= map(select(has("id")))' win1.goals.json | diff - ../../tests/oracles/planning/complete.json
