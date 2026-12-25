// witness
story("f9114633540afa98c3bb97d1b07ffafd0c0aa20ce179d48aa7e5f46953e0904d");
fn asked() { holds("prompt=f012") }
fn monica() { holds("in=#68:#207") }
win("pc=16dfc");

on("answer", || asked(), || {
    while asked() {
        cmd("yes");
    }
});
cmds("n; n; ring bell; e");
wait_until(|| in_room("office"));
cmds("sit on wooden chair; read note");
wait_until(|| holds("in=muddy handgun:office path"));
cmds("stand up; push button; examine clock; get keys; examine keyhole; unlock back door");
cmds("open back door; e; s; get muddy handgun; n; w; analyze powder; examine window");
cmds("get green wire; w; n; n; open butler's door; w; open mystery book; get receipt");
cmds("read receipt; e; s; s; unlock garage door; open garage door; s; unlock workshop door");
cmds("open workshop door; e; wait for duffy; analyze muddy handgun; wait for duffy");
cmds("analyze green wire; wait for duffy");
off("answer");
while !holds("in=#68:#197") {
    if asked() {
        cmd("yes");
    } else {
        cmd("wait");
    }
}
if asked() {
    cmd("no");
}
walk("#197");
while !holds("in=#68:#197") {
    if asked() {
        cmd("yes");
    } else {
        cmd("wait");
    }
}
if asked() {
    cmd("no");
}
cmd("ask monica about mr. linder");
while !monica() {
    if asked() {
        cmd("yes");
    } else {
        cmd("wait");
    }
}
if asked() {
    cmd("no");
}
walk("#207");
cmds("handcuff monica; search monica; unlock clock; open clock; search monica");
while !(peek(13) == 0) {
    if asked() {
        cmd("yes");
    } else {
        cmd("wait");
    }
}
if asked() {
    cmd("no");
}
cmds("arrest monica; yes");
