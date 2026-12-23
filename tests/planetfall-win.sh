#!/bin/bash
set -euo pipefail
source tests/planetfall-fixture.sh
mkdir -p target/ablation
output=target/ablation/planetfall
start=$(date +%s%N)
commands=$(mktemp "$output.XXXXXXXX")
trap 'rm -f "$commands"' EXIT
awk '
    function repeat(cmd, count) {while (count-- > 0) print cmd}
    function emit(section, color,    i, cmd) {
        for (i=1; i<=size[section]; i++) {
            cmd=steps[section,i]
            sub(/\[COLOR\]/, color, cmd)
            print cmd
        }
    }
    /^    w\. get/ {started=1}
    !started {next}
    /^    [a-z]/ {
        if (!active) section++
        active=1
        sub(/^ +/, "")
        n=split($0, commands, /[.] */)
        for (i=1; i<=n; i++)
            if (commands[i]!="") steps[section,++size[section]]=commands[i]
        next
    }
    {active=0}
    END {
        if (section!=8) exit 1
        repeat("wait",8)
        emit(1)
        emit(2,"gray")
        emit(2,"brown")
        emit(3)
        print "e"
        emit(4)
        print "wait"
        emit(5)
        print "wait"
        emit(6)
        repeat(steps[6,size[6]],4)
        emit(7)
        repeat(steps[7,size[7]],5)
        emit(8)
    }
' "$source_file" >"$commands"
echo "f37540a345441532734c80469d6097edfb46215b3dafece83fa67e323515de9d  $commands" | sha256sum -c -
verify_planetfall 1 "$commands" "$output.log"
mv "$commands" "$output.win"
awk -v elapsed="$(($(date +%s%N)-start))" 'END {
    printf "Planetfall seed 1, %d/%d commands verified, %.2f/s\n", NR, NR, NR*1e9/elapsed
}' "$output.win" >&2
