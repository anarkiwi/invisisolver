// cutthroats
story("7b163a675a494a6373fc98742d02c11dc11d6e4178c3caeaadf6f250c90c5e1a");
fn asked() { holds("prompt=96c6") }
fn coin() { peek(184) == 1 }
win("pc=110c6");
lose(|| holds("prompt=9638") && !holds("pc=110c6"));
watch("pc=110c6");
let chip = "";

on("shark", || here("shark"), || {
    cmd("open shark repellent");
});
cmds("wind watch; get out of bed; open dresser; get passbook and room key; open door; n");
cmds("close door; lock door");
walk("The Shanty");
cmds("sit; order food; order drink; eat food; drink drink");
wait_until(|| peek(17) >= 4);
cmds("yes; get out of chair");
walk("#154");
wait_until(|| peek(75) != 0);
cmds("n; withdraw $603");
walk("#153");
cmd("drop passbook");
walk("#169");
wait_until(|| peek(15) >= 4);
walk("Point Lookout");
wait_until(|| peek(14) >= 1);
cmds("yes; show $500");
if coin() {
    cmd("yes");
} else {
    cmd("no");
}
walk("Outfitters Int'l");
wait_until(|| peek(12) > 0);
chip = peek(12);
cmd(`give $${chip}`);
cmd("buy flashlight and repellent");
if !coin() {
    cmds("buy c battery and putty; buy electromagnet; rent compressor");
}
walk("The Shanty");
cmds("sit; order food; order drink; eat food; drink drink; get out of chair");
walk("Ferry Landing");
wait_until(|| holds("in=Merchant Seaman's card:McGinty"));
walk("#152");
wait_until(|| holds("in=Merchant Seaman's card:envelope") && !holds("in=McGinty:McGinty Salvage") && !holds("in=McGinty:#162"));
cmds("open window; enter window; get envelope; n");
if !coin() {
    walk("Upstairs Hallway");
    cmds("unlock door; open door; s; get all from closet; n; close door; lock door");
    walk("#97");
    walk("#61");
    cmd("hide envelope under bunk");
    walk("#58");
} else {
    walk("#97");
    walk("#80");
    cmd("hide envelope under bunk");
    walk("#73");
}
while !(peek(103) != 0 && peek(102) != 0) {
    if here("Johnny Red") {
        if coin() {
            cmds("latitude is 40; longitude is 45");
        } else {
            cmds("latitude is 25; longitude is 25");
        }
    } else {
        cmd("wait");
    }
}
if coin() {
    walk("#80");
} else {
    walk("#61");
}
wait_until(|| holds("in=cretin:bunk"));
cmds("get out of bunk; get envelope");
if coin() {
    walk("#86");
    cmd("get flashlight and repellent and suit");
    walk("#77");
    cmds("eat stew; drink water");
    walk("#73");
    cmds("show envelope to johnny; wear suit");
    walk("#91");
    wait_until(|| here("Johnny Red"));
    cmds("attach airhose to suit; turn on compressor; dive in ocean; turn on flashlight");
    while !in_room("Top Deck") {
        cmd("d");
    }
    cmds("d; s; get iron bar; s; s; move bunks with bar; wedge bar under bunks; s; d; n; n");
    cmds("n; get sword; n; push maple chest south; push maple chest south");
    cmd("push oak chest west");
    wait_until(|| here("#28"));
    cmds("get orange line; tie orange line to oak chest; pull orange line; e");
    cmds("push maple chest south; push maple chest south; stand on maple chest; u; n; n");
    cmds("push cask north; push cask north; stand on cask; cut rope with sword; drop sword");
    cmd("u");
    while !holds("pc=110c6") {
        cmd("u");
    }
} else {
    cmds("get wet suit; wear wet suit; get flippers; wear flippers; get mask; get air tank");
    walk("#65");
    cmds("get drill; open panel; get c battery; put c battery in drill; close panel");
    cmds("fill tank with air; get flashlight; get canister; get tube; get electromagnet");
    walk("#60");
    cmds("eat stew; drink water; wear mask");
    walk("#58");
    cmd("show envelope to johnny");
    walk("#67");
    cmd("wear air tank");
    wait_until(|| here("Johnny Red"));
    cmds("dive in ocean; turn on flashlight");
    while !in_room("Top Deck") {
        cmd("d");
    }
    cmds("d; d; s; open door; s; put magnet on mine; turn on magnet; drop magnet; u");
    cmds("remove tank; s; s; turn drill on; drill safe with drill; turn drill off");
    cmds("get glass case; n; n; wear air tank; d; n; u; turn drill on; drill case with drill");
    cmds("open tube; put glob on case; d; n");
    while !holds("pc=110c6") {
        cmd("u");
    }
}
