#!/bin/bash
set -euo pipefail
umask 077
mkdir -p target/oracle target/ablation
source_file=target/oracle/planetfall.step1
story=target/planetfall.z3
output=target/ablation/planetfall
start=$(date +%s%N)
commands=$(mktemp "$output.XXXXXXXX")
trap 'rm -f "$commands"' EXIT
if [[ ! -s $source_file ]]; then
    curl -fsSL https://www.ifarchive.org/if-archive/infocom/hints/solutions/planetfall.step1 -o "$source_file"
fi
sha256sum -c - <<HASHES
d5ba45dda8f167875abfdc86955efdbcf1d14df46088582962d1d8b66b01a23d  $source_file
94add8ed336846aad0130cd3db08a83f6e38f0a2180412b25432b6cfb8ccf80e  $story
HASHES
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
/usr/games/dfrotz -m -p -s 1 "$story" <"$commands" >"$output.log"
grep -Fq 'your promotion to Lieutenant First Class.' "$output.log"
grep -Fq 'Your score would be 80 (out of 80 points)' "$output.log"
mv "$commands" "$output.win"
awk -v elapsed="$(($(date +%s%N)-start))" 'END {
    printf "Planetfall seed 1, %d/%d commands verified, %.2f/s\n", NR, NR, NR*1e9/elapsed
}' "$output.win" >&2
