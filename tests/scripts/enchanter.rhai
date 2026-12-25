// Enchanter

story("bc9b99be980a1aa67c1aef89d4e5878f1f03edab62fe43ae23b2f7e2c41b1dc8");
win("pc=d3cb");
lose(|| holds("prompt=7eac") && !won());

/// Global 19 is the player's fatigue, below zero when there is none to sleep off.
fn rest() { if peek(19) >= 0 { cmd("sleep"); } }

/// Global 16 is set while the adventurer is a friend. Vaxum wears off after 20 turns.
fn befriend(adventurer) {
    if peek(16) != 0 { return; }
    rest();
    cmd("learn vaxum");
    while peek(16) == 0 {
        walk(adventurer);
        if here(adventurer) { cmd("vaxum adventurer"); }
    }
}

/// He pockets the map (#6) and the pencil and wanders off, but hands them to a friend.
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
    if !carry(item) { rest(); }
}

// Globals 165 and 64 are above zero in thirst and in hunger.
on("thirst", || peek(165) > 0 && carry("jug"), || cmd("drink water"));
on("hunger", || peek(64) > 0 && carry("loaf of bread"), || cmd("eat bread"));

cmds("ne; enter shack; open oven; get bread; get jug; get lantern; exit shack; ne; se; ne");
cmds("fill jug; sw; se; sw; sw; s; gnusto rezrov spell; ne; ne; e; e");
cmds("learn rezrov; rezrov gate; e; s; s; frotz lantern; e; e; turn off lantern");
cmds("move lighted portrait; get black scroll; gnusto ozmoo spell; learn frotz");
cmds("frotz lantern; learn ozmoo; w; n; drop all; n; e; e");
wait_until(|| in_room("Cell"));
cmd("ozmoo myself");
wait_until(|| in_room("Sacrificial Altar"));
cmds("d; w; w; s; cut rope with dagger; drop dagger; get book; get bread; get jug");
cmds("get lantern; open box; get vellum scroll; gnusto melbor spell; learn melbor");
must("melbor myself", || peek(48) != 0);
walk("Jewel Room");
cmds("get egg; turn handle; press knob; pull slide; move crank; push button");
cmd("get shredded scroll");
walk("North Gate");
cmds("learn rezrov; rezrov gate; n; get crumpled scroll; gnusto krebf spell");
wait_until(|| carry("faded scroll"), "learn krebf; krebf shredded scroll");
cmd("gnusto zifmia spell");
walk("Library");
cmds("examine tracks; reach into hole; gnusto gondar spell");
walk("Bedroom");
wait_until(|| peek(19) >= 0);
cmds("lie down; stand up; examine post; press button; get gold leaf scroll");
cmd("gnusto vaxum spell");
walk("Dungeon");
cmds("open door; n; read writings; move block; e; get stained scroll; gnusto exex spell; w");
cmd("s");
walk("Beach");
cmds("learn nitfol; nitfol turtle; turtle, follow me; nw; n; e; u; learn exex; exex turtle");
must("turtle, se and get scroll then nw", || here("brittle scroll"));
cmd("get brittle scroll");
walk("Hall of Mirrors Four");
cmds("learn zifmia; learn vaxum; learn blorb");
// Global 119 is set while the adventurer shows in the mirror.
while peek(119) == 0 {
    if !within("#182", "jug") {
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

// He follows a friend, though he sometimes lags or strays.
while !opened("simple wooden door") {
    befriend("#44");
    walk("#44");
    walk("Guarded Door");
    if here("#44") { cmd("adventurer, open door"); }
}
// The load limit shrinks with fatigue, and he stops for the egg.
cmd("drop egg, jug and bread");
cmd("n");

while !(carry("#6") && carry("badly worn pencil")) {
    wanted("badly worn pencil", "pencil", "#44");
    wanted("#6", "map", "#44");
}
walk("Dungeon");
cmds("D; draw line from F to P; wait; erase line between B and R; erase line between M and V");
cmds("draw line from B to J; E; SE; SE; SW; drop map; drop pencil");
wait_until(|| carry("powerful scroll"), "get scroll");
cmds("ne; nw; nw; w; u; u");
rest();
cmds("learn vaxum; learn gondar");
walk("Junction");
cmds("e; e; kulcad stairs; izyuk myself; e; gondar dragon; vaxum being; guncho krill");
