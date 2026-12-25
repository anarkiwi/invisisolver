// suspect
story("cdfc32fc1512f2fa89410656d7015204e94efff8aeda93a0c60cbda6eedfc30b");
fn asked() { holds("prompt=7f2c") }
win("pc=1a11e");
lose(|| holds("pc=178ea"));
watch("pc=178ea");
watch("pc=1a11e");

walk("Long Hall South");
while !in_room("Long Hall Begins") {
    cmd("s");
}
walk("Entry Hall");
while !holds("in=#80:Front Porch") {
    if asked() {
        cmd("yes");
    } else {
        cmd("wait 1 minute");
    }
}
if asked() {
    cmd("no");
}
cmds("open front door; examine weather");
walk("East Coat Closet");
cmd("examine wet overcoat");
walk("Hall at Office");
cmds("n; examine basket; take business card; take manila folder; take fairy mask");
cmds("look into fairy mask; drop notebook; drop pen; n; w; open tool chest; take crowbar");
cmd("hide behind bmw");
while !holds("in=trust folder:BMW's trunk") {
    if asked() {
        cmd("yes");
    } else {
        cmd("wait 1 minute");
    }
}
if asked() {
    cmd("no");
}
while holds("in=#170:Garage") {
    if asked() {
        cmd("yes");
    } else {
        cmd("wait 1 minute");
    }
}
if asked() {
    cmd("no");
}
cmds("stand; open bmw's trunk with crowbar; drop crowbar; take trust folder; read documents");
walk("Office");
walk("Near Fireplace");
while !holds("in=sheet of paper:fieldstone fireplace") {
    if asked() {
        cmd("yes");
    } else {
        cmd("wait 1 minute");
    }
}
if asked() {
    cmd("no");
}
cmds("take paper; read paper");
walk("East Coat Closet");
cmd("take wet overcoat");
walk("Kitchen");
cmd("take basket");
while !(peek(28) == 1) {
    walk("#50");
    cmd("show business card to detective");
}
while !(peek(25) == 1) {
    walk("#50");
    cmd("show paper to detective");
}
while !(peek(27) == 1) {
    walk("#50");
    cmd("show manila folder to detective");
}
while !(peek(26) == 1) {
    walk("#50");
    cmd("show trust folder to detective");
}
while !(peek(31) == 1) {
    walk("#50");
    cmd("show wet overcoat to detective");
}
while !(peek(22) == 1) {
    walk("#50");
    cmd("tell detective about weather");
}
while !(peek(29) == 1) {
    walk("#50");
    cmd("show dark hair to detective");
}
while !(peek(30) == 1) {
    walk("#50");
    cmd("detective, fingerprint glass");
}
while holds("in=Sergeant Duffy:Police Laboratory") {
    if asked() {
        cmd("yes");
    } else {
        cmd("wait 1 minute");
    }
}
if asked() {
    cmd("no");
}
while !holds("pc=1a11e") {
    walk("#50");
    cmd("detective, arrest michael and alicia");
}
