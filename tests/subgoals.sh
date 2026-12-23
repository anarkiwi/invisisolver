#!/bin/bash
set -euo pipefail
if (($# != 3)); then
    echo "usage: $0 CAUSAL_SOLVER SUBGOALS_SOLVER NEW_OUTPUT_DIR" >&2
    exit 2
fi
umask 077
out=$3
mkdir -- "$out"
export RAYON_NUM_THREADS=2
python - "$out" <<'PY'
import sys
from pathlib import Path
from fixturecache import Cache, Manifest

cache = Cache(offline=True)
manifest = Manifest.load("tests/infocom.toml")
for name in ("hollywoodhijinx", "witness"):
    path = cache.resolve(manifest[name])
    (Path(sys.argv[1]) / f"{name}.z3").symlink_to(path.resolve())
PY
sed -nE "s/^echo '([0-9a-f]{64}  target\/(zork1|planetfall|suspended)\.z3)'.*/\1/p" tests/fixtures.sh >"$out/pins"
[[ $(wc -l <"$out/pins") == 3 ]]
sha256sum -c --status "$out/pins"
cat >"$out/cases" <<'CASES'
leaflet zork1 2 state=carry(leaflet)
garlic zork1 10 state=carry(clove of garlic);at(West of House)
card planetfall 1 state=carry(ID card)
deck planetfall 3 state=carry(ID card);at(Deck Eight)
poet suspended 3 in=tres:Poet
robots suspended 6 in=tres:Poet;quart:Sensa
business hollywoodhijinx 3 state=carry(business card)
mailbox hollywoodhijinx 4 state=carry(business card);carry(yellowed piece of paper)
telegram witness 3 state=telegram:front porch
yard witness 5 state=telegram:front porch;at(front yard)
CASES
sha256sum -- "$1" "$2" "$0" "$out/cases" target/{zork1,planetfall,suspended}.z3 "$out"/*.z3 >"$out/hashes"
start=$SECONDS
total=$((2 * $(wc -l <"$out/cases")))
done_count=0
errors=0
{
    printf 'case\tpolicy\tstatus\tlength\texecutions\tsearch\n'
    while read -r name story depth goal; do
        file=target/$story.z3
        generator=--explore
        case "$story" in
            suspended) generator=--actors ;;
            hollywoodhijinx|witness) file=$out/$story.z3 ;;
        esac
        for policy in causal subgoals; do
            solver=$1
            if [[ $policy == subgoals ]]; then solver=$2; fi
            prefix=$out/$name-$policy
            args=("$solver" "$file" "$goal" "$depth" 1 --graph --frotz --states=1000 "$generator" "--$policy")
            printf "RAYON_NUM_THREADS=%s" "$RAYON_NUM_THREADS" >"$prefix.cmd"
            printf " %q" "${args[@]}" >>"$prefix.cmd"
            echo >>"$prefix.cmd"
            rc=0
            "${args[@]}" </dev/null >"$prefix.out" 2>"$prefix.err" || rc=$?
            log=$prefix.err
            mode=-
            if grep -Eq 'using symbolic search|retrying with all generated commands' "$log"; then
                mode=fallback
            elif grep -q "^causal targets=" "$log"; then
                mode=guided
            fi
            runs=$(sed -nE 's/^graph pass=.* executions=([0-9]+) .*/\1/p' "$log" | tail -n 1)
            length=-
            status=error
            if ((rc == 0)); then
                moves=$(awk -F ' / ' '/^goal reached: .+/{n=NF} END {print n+0}' "$prefix.out")
                if [[ -n $runs && $mode != - ]] && ((moves > 0 && moves <= depth)) &&
                    [[ $(grep -c '^policy node=' "$log") == "$moves" ]]; then
                    length=$moves
                    status=solved
                fi
            elif ((rc == 1)) && grep -Eq '^Error: no winning policy within [0-9]+ moves ' "$log"; then
                status=miss
            elif ((rc == 1)) && grep -Eq '^Error: graph (state|execution) budget exceeded$' "$log"; then
                status=budget
                runs=-
            fi
            if [[ $status == solved ]]; then
                sed -n 's/^goal reached: //p' "$prefix.out" | sed 's@ / @\n@g' >"$prefix.route"
                sed '$s/.*/look/' "$prefix.route" >"$prefix.control"
                replay=("$solver" "$file" "$goal" 0 1 --frotz "$generator")
                if ! "${replay[@]}" "--from=$prefix.route" >"$prefix.replay" 2>&1 ||
                    "${replay[@]}" "--from=$prefix.control" >"$prefix.negative" 2>&1 ||
                    ! grep -q '^Error: live move budget exhausted$' "$prefix.negative"; then
                    status=error
                fi
            fi
            if [[ $status == error ]]; then
                errors=1
                echo "$name $policy failed (exit $rc), see $log" >&2
            fi
            printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$name" "$policy" "$status" "$length" "${runs:--}" "$mode"
            ((++done_count))
            awk -v i="$done_count" -v n="$total" -v t="$((SECONDS-start))" 'BEGIN {
                printf "subgoals %d/%d, %.2f runs/s\n", i, n, i/(1+t)
            }' >&2
        done
    done <"$out/cases"
    sha256sum -c --status "$out/hashes"
    exit "$errors"
} | tee "$out/results.tsv"
