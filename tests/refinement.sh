#!/bin/bash
set -euo pipefail
solver=target/release/invisisolver
cases=target/oracle
if [[ ! -s $cases/puzzle || ! -s $cases/escape ]]; then
    tests/walkthroughs.sh
fi
learn_projection() {
    "$solver" "target/$1.z3" --refine="${PROBE:-look}" "$2" "$cases/$3" >"$cases/$1.model"
    jq -ce '.refinement | select(.unresolved == 0) | {training,pairs,rooms,holdout}' "$cases/$1.model"
    jq '{story, refinement: (.refinement | {rooms, unresolved})}' "$cases/$1.model" >"$cases/$1.key"
}
try_projection() {
    local game=$1 goal=$2 depth=$3 prefix=$4 marker=$5
    shift 5
    local args=("target/$game.z3" "$goal" "$depth" 1 --frotz)
    if [[ -n $prefix ]]; then args+=("--from=$prefix"); fi
    if "$solver" "${args[@]}" --world "$@" >"$cases/$game.control" 2>&1; then
        echo "Unexpected success with plain world key" >&2
        exit 1
    fi
    grep -F 'no route within' "$cases/$game.control"
    "$solver" "${args[@]}" --world="$cases/$game.key" "$@" >"$cases/$game.search" 2>&1
    grep '^goal reached: ' "$cases/$game.search"
    {
        if [[ -n $prefix ]]; then cat "$prefix"; fi
        sed -n 's/^goal reached: //p' "$cases/$game.search" | sed 's| / |\n|g'
    } >"$cases/$game.path"
    /usr/games/dfrotz -m -p -s 1 "target/$game.z3" <"$cases/$game.path" >"$cases/$game.replay"
    grep -Fx "$marker" "$cases/$game.replay"
}
learn_projection planetfall room=Courtyard escape
try_projection planetfall 'room=Escape Pod' 12 '' 'Escape Pod' w wait
learn_projection zork3 'you exit the puzzle' puzzle
try_projection zork3 'room=Side Room' 11 tests/royal.txt 'Side Room' n ne e se s sw w nw \
  'push east wall' 'push south wall' 'push west wall' 'push north wall' 'get book' 'put book in slot'
