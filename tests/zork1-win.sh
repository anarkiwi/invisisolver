#!/bin/bash
set -euo pipefail
umask 077
tests/guide-fixtures.sh
cd target/ablation
echo '37084966477dff679282de42974b2077156b1bd68fad92a65d4ea94d8eb64d79  ../zork1.z3' | sha256sum -c -

# V-HELLO advances the seed-1 combat draw. The third knife blow kills the thief.
LC_ALL=C awk -F'"' '
    /^zork1 = / { game=1 }
    game && $2=="walkthrough" {
        n=split(tolower($4),cmd,"/")
        for (i=1; i<=n; i++) {
            if (cmd[i]!="attack thief with nasty knife") print cmd[i]
            if (cmd[i]=="get nasty knife") print "hello"
        }
        exit
    }
' zork1.jericho >zork1.win
echo '3f86ce1fa35a9b5f4df19207735a50888f18263a331a7c1d558f6d0a23e91d6e  zork1.win' | sha256sum -c -

/usr/games/dfrotz -m -p -s 1 ../zork1.z3 <zork1.win >zork1.out
grep -F 'Inside the Barrow' zork1.out
grep -F 'Your score is 350 (total of 350 points)' zork1.out
grep -F 'rank of Master Adventurer' zork1.out
