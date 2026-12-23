#!/bin/bash
set -euo pipefail
umask 077
game=${1:?expected suspended, zork1, zork2 or zork3 and optional seeds}
shift
guide=target/ablation/zork1.jericho
case "$game" in
    suspended)
        guide=target/oracle/suspended.txt
        ending="You successfully completed your task"
        result="your ranking was 1."
        ;;
    zork1)
        ending="Inside the Barrow"
        result="Your score is 350 (total of 350 points)"
        ;;
    zork2)
        ending="conquered the Wizard of Frobozz"
        result="Your score would be 400 (total of 400 points)"
        ;;
    zork3)
        ending="completed your quest in ZORK."
        result="Your potential is 7 of a possible 7"
        ;;
    *) echo "Unknown game: $game" >&2; exit 1 ;;
esac
tests/guide-fixtures.sh
out=target/guided/$game
mkdir -p "$out"
if (($# == 0)); then set -- 1; fi
index=0
for seed in "$@"; do
    [[ $seed =~ ^[1-9][0-9]*$ ]] || { echo "Expected a positive seed" >&2; exit 1; }
    index=$((index+1))
    echo "$game $index/$#, seed $seed" >&2
    run=$out/seed-$seed
    target/release/invisisolver "target/$game.z3" "--$game" "$guide" "$seed" >"$run.json"
    jq -er --argjson seed "$seed" --arg game "$game" '
        select(.seed == $seed and .solved == true and .game == $game)
        | .commands | select(type == "array" and length > 0)
        | select(all(.[]; type == "string" and length > 0 and (test("[\r\n]") | not)))
        | .[]
    ' "$run.json" >"$run.commands"
    /usr/games/dfrotz -m -p -w 240 -s "$seed" "target/$game.z3" <"$run.commands" >"$run.log"
    grep -Fq "$ending" "$run.log"
    grep -Fq "$result" "$run.log"
    echo "dfrotz verified $game seed $seed, $result" >&2
done
