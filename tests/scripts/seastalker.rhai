// seastalker
story("502e5c8e4cb82726ab61683f4d92afbb31f90fcb98b9b3dc3dbd4f97841c5582");
fn asked() { holds("prompt=16bc4") }
win("pc=ad5a");
lose(|| holds("prompt=1a447") && !holds("pc=ad5a"));
watch("pc=ad5a");

cmds("alex; smith; yes; turn on videophone; adjust videophone; get microphone");
cmds("turn on microphone; ask bly about problem; ask bly about monster; z; no");
cmds("drop microphone; n; turn on computestor; ask computestor about videophone; e");
cmds("open door; e; examine electric panel; close circuit breaker; e");
cmds("ask kemp about circuit breaker; w; w; s; s; w; take capsule; n; s; push test button");
cmds("read sign; ask tip for tool; open access panel; enter access panel");
cmds("fix voltage regulator; exit; close access panel; close hatch");
cmds("insert capsule into reactor; close reactor; turn reactor on; fill tank; open gate");
cmds("start engines; open throttle; push joystick east; d");
while !(peek(226) >= 12) {
    cmd("e");
}
while !(peek(226) >= 20) {
    cmd("ne");
}
while !(peek(225) >= 21) {
    cmd("n");
}
while !(peek(226) >= 24) {
    cmd("ne");
}
cmd("set depth to 15 meters");
while !(peek(226) >= 28) {
    cmd("ne");
}
while !(peek(226) <= 26) {
    cmd("nw");
}
while !(peek(225) >= 38) {
    cmd("n");
}
while !(peek(219) != 10877) {
    cmd("e");
}
cmd("turn on autopilot");
if holds("clear=voltage regulator,13") {
    cmd("set throttle to fast");
}
while !holds("clear=#215,19") {
    if asked() {
        cmd("yes");
    } else {
        cmd("wait 1 turn");
    }
}
cmd("dock");
while !holds("set=entry hatch,18") {
    cmd("open hatch");
}
cmds("ask tip for magazine; exit scimitar; n; n; n; open air supply system with tool");
cmds("get relay; screw relay into space");
on("answer", || asked(), || {
    while asked() {
        cmd("yes");
    }
});
cmds("se; s; get bazooka; n; e");
while !holds("in=#105:Aquadome office") {
    if asked() {
        cmd("yes");
    } else {
        cmd("wait 1 turn");
    }
}
cmds("ask bly about evidence; open box with tool; look in box; w; get wrench");
cmds("open office door; w");
while !here("#101") {
    walk("reception area");
    if !here("#101") {
        cmd("wait 1 turn");
    }
}
cmd("give magazine to doc");
while !(holds("in=dart gun:#101") && here("#101")) {
    cmd("wait 1 turn");
}
while !holds("in=Emergency Survival Unit:#254") {
    cmd("wait 1 turn");
}
off("answer");
cmds("put dart gun on claw; s; put bazooka on claw; yes");
if asked() {
    cmd("no");
}
cmd("ask tip about fine grid");
if asked() {
    cmd("yes");
}
if asked() {
    cmd("yes");
}
if asked() {
    cmd("no");
}
cmds("s; d; take syringe; exit");
while !here("#101") {
    walk("reception area");
    if !here("#101") {
        cmd("wait 1 turn");
    }
}
cmd("ask doc to analyze syringe");
while !(holds("in=hypodermic syringe:#101") && here("#101")) {
    cmd("wait 1 turn");
}
cmd("arrest bill");
walk("Aquadome office");
cmds("turn off electricity; turn on electricity");
walk("docking tank entrance");
cmds("s; d; fill tank");
while !holds("set=docking tank gate,18") {
    cmd("open gate");
}
cmds("turn on engine; s; set throttle to medium; se");
on("answer", || asked(), || {
    while asked() {
        cmd("yes");
    }
});
while !(peek(171) != 0) {
    cmd("wait 1 turn");
}
cmds("e; e; close throttle");
while !(peek(173) == 1) {
    cmd("wait 1 turn");
}
cmd("aim bazooka at sea cat");
off("answer");
cmd("shoot sea cat with bazooka");
while !holds("pc=ad5a") {
    cmd("yes");
}
