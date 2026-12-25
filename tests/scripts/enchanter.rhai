// enchanter
story("bc9b99be980a1aa67c1aef89d4e5878f1f03edab62fe43ae23b2f7e2c41b1dc8");
fn thirsty() { peek(165) > 0 && carry("jug") }
fn hungry() { peek(64) > 0 && carry("loaf of bread") }
fn is_protected() { peek(48) != 0 }
fn adventurer_in_mirror() { peek(119) != 0 }
win("pc=d3cb");
lose(|| holds("prompt=7eac") && !holds("pc=d3cb"));
watch("pc=d3cb");

cmds("NE; enter shack; open oven; get bread; get jug; get lantern; exit shack; NE; SE; NE");
cmds("fill jug; SW; SE; SW; SW; S; gnusto rezrov spell; NE; NE; E; E");
on("thirst", || thirsty(), || {
    cmd("drink water");
});
on("hunger", || hungry(), || {
    cmd("eat bread");
});
cmds("learn rezrov; rezrov gate; E; S; S; frotz lantern; E; E; turn off lantern");
cmds("move lighted portrait; get black scroll; gnusto ozmoo spell; learn frotz");
cmds("frotz lantern; learn ozmoo; W; N; drop all; N; E; E");
wait_until(|| in_room("Cell"));
cmd("ozmoo myself");
wait_until(|| in_room("Sacrificial Altar"));
cmds("D; W; W; S; cut rope with dagger; drop dagger; get book; get bread; get jug");
cmds("get lantern; open box; get vellum scroll; gnusto melbor spell; learn melbor");
cmd("melbor myself");
if !is_protected() { throw "expected @protected"; }
walk("Jewel Room");
cmds("get egg; turn handle; press knob; pull slide; move crank; push button");
cmd("get shredded scroll");
walk("North Gate");
cmds("learn rezrov; rezrov gate; N; get crumpled scroll; gnusto krebf spell");
while !carry("faded scroll") {
    cmds("learn krebf; krebf shredded scroll");
}
cmd("gnusto zifmia spell");
walk("Library");
cmds("examine tracks; reach into hole; gnusto gondar spell");
walk("Bedroom");
wait_until(|| peek(19) >= 0);
cmds("lie down; stand up; examine post; press button; get gold leaf scroll");
cmd("gnusto vaxum spell");
walk("Dungeon");
cmds("open door; N; read writings; move block; E; get stained scroll; gnusto exex spell; W");
cmd("S");
walk("Beach");
cmds("learn nitfol; nitfol turtle; turtle, follow me; NW; N; E; U; learn exex; exex turtle");
cmd("turtle, SE and get scroll then NW");
if !here("brittle scroll") { throw "expected state=here(brittle scroll)"; }
cmd("get brittle scroll");
walk("Hall of Mirrors Four");
cmds("learn zifmia; learn vaxum; learn blorb");
while !adventurer_in_mirror() {
    if !holds("in=#182:jug") {
        walk("Shady Brook");
        cmd("fill jug");
        walk("Hall of Mirrors Four");
    }
    if peek(19) >= 0 {
        cmds("sleep; learn zifmia; learn vaxum; learn blorb");
    } else {
        cmd("wait");
    }
}
cmds("zifmia adventurer; vaxum adventurer; show egg to adventurer");

// Vaxum wears off after 20 turns.
fn is_friend() { peek(16) != 0 }
fn befriend(adventurer) {
    if is_friend() { return; }
    if peek(19) >= 0 { cmd("sleep"); }
    cmd("learn vaxum");
    while !is_friend() {
        walk(adventurer);
        if here(adventurer) { cmd("vaxum adventurer"); }
    }
}

// He follows a friend, though he sometimes lags or strays.
while !opened("simple wooden door") {
    befriend("#44");
    walk("#44");
    walk("Guarded Door");
    if here("#44") { cmd("adventurer, open door"); }
}
// The load limit shrinks with fatigue, and he stops for the egg.
cmd("drop egg, jug and bread");
cmd("N");

// He pockets the map (#6) and the pencil and wanders off, but hands them to a friend.
fn wanted(item, word, adventurer) {
    if carry(item) { return; }
    if within(item, adventurer) {
        befriend(adventurer);
        walk(adventurer);
        if !here(adventurer) { return; }
    } else {
        walk(item);
    }
    cmd("get " + word);
    // Sleep restores the strength to carry it.
    if !carry(item) && peek(19) >= 0 { cmd("sleep"); }
}
while !(carry("#6") && carry("badly worn pencil")) {
    wanted("badly worn pencil", "pencil", "#44");
    wanted("#6", "map", "#44");
}
walk("Dungeon");
cmds("D; draw line from F to P; wait; erase line between B and R; erase line between M and V");
cmds("draw line from B to J; E; SE; SE; SW; drop map; drop pencil");
while !carry("powerful scroll") { cmd("get scroll"); }
cmds("NE; NW; NW; W; U; U");
if peek(19) >= 0 {
    cmd("sleep");
}
cmds("learn vaxum; learn gondar");
walk("Junction");
cmds("E; E; kulcad stairs; izyuk myself; E; gondar dragon; vaxum being; guncho krill");
