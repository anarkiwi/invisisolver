// Enchanter
//
// Every task starts from anywhere with the spell book, the lit lantern, the bread and the jug.

story("bc9b99be980a1aa67c1aef89d4e5878f1f03edab62fe43ae23b2f7e2c41b1dc8");
player("#55");
win("pc=d3cb");
// Global 156 counts deaths.
lose(|| peek(156) > 0);

/// Global 19 is the player's fatigue, below zero when there is none to sleep off. Two levels up it
/// confuses the spells learned, and sleep takes them away, so rest before learning any.
fn rest() {
    if peek(19) >= 0 { cmds(if in_room("Bedroom") { "lie down; stand up" } else { "sleep" }); }
}

/// Take a stage that leads to a condition before the spells it learns are confused.
fn refreshed(stage, done) {
    rest();
    when_lucky(stage, done, || { cmd("wait"); rest(); });
}

/// Global 16 is set while the adventurer (#44) is a friend. Vaxum wears off after 20 turns.
fn befriend() {
    if peek(16) != 0 { return; }
    rest();
    cmd("learn vaxum");
    while peek(16) == 0 {
        walk("#44");
        if here("#44") { cmd("vaxum adventurer"); }
    }
}

/// Take something wherever it is. The adventurer pockets what he finds and wanders off, but hands it
/// to a friend. The load limit shrinks with fatigue.
fn take(object, word) {
    while !carry(object) {
        if within(object, "#44") { befriend(); }
        walk(object);
        cmd("get " + word);
        if !carry(object) { rest(); }
    }
}

// Globals 165 and 64 are above zero in thirst and in hunger.
on("thirst", || peek(165) > 0 && carry("jug") && within("#182", "jug"), || cmd("drink from jug"));
on("hunger", || peek(64) > 0 && carry("loaf of bread"), || cmd("eat bread"));

// A full jug lasts for six drinks.
upkeep("water", || peek(165) >= 3, || {
    walk("Shady Brook");
    cmds("fill jug; fill jug");
});

task("castle", [], || {
    cmds("ne; enter shack; open oven; get bread; get jug; get lantern; exit shack; ne; se; ne");
    cmds("fill jug; sw; se; sw; sw; s; gnusto rezrov spell; ne; ne; e; e");
    cmds("learn rezrov; rezrov gate; e; frotz lantern");
});

// The portrait shines only in the dark.
task("ozmoo", ["castle"], || {
    walk("Gallery");
    cmds("turn off lantern; move lighted portrait; get black scroll; gnusto ozmoo spell; learn frotz");
    cmd("frotz lantern");
});

// The sacrifice brings the dagger, the only blade for the rope around the box. The adventurer
// pockets whatever stays behind in the closet.
task("melbor", ["ozmoo"], || {
    rest();
    walk("Closet");
    cmds("learn ozmoo; drop all; n; e; e");
    wait_until(|| in_room("Cell"));
    cmd("ozmoo myself");
    wait_until(|| in_room("Sacrificial Altar"));
    cmds("d; w; w; s; cut rope with dagger; drop dagger; get book; get bread; get jug");
    if here("brittle scroll") { cmd("get brittle scroll"); }
    cmds("get lantern; open box; get vellum scroll; gnusto melbor spell; learn melbor");
    must("melbor myself", || peek(48) != 0);
});

// The melbor spell keeps off the hordes, who take others from the north of the castle to the altar.
task("egg", ["melbor"], || {
    walk("Jewel Room");
    cmds("get egg; turn handle; press knob; pull slide; move crank; push button");
    cmd("drop egg");
    take("shredded scroll", "shredded scroll");
});

task("zifmia", ["egg"], || {
    if !carry("shredded scroll") {
        walk("shredded scroll");
        must("get shredded scroll", || carry("shredded scroll"));
    }
    walk("North Gate");
    refreshed("learn rezrov; rezrov gate; n; get crumpled scroll", || carry("slightly crumpled scroll"));
    cmd("gnusto krebf spell");
    refreshed("learn krebf; krebf shredded scroll", || carry("faded scroll"));
    cmd("gnusto zifmia spell");
});

task("gondar", ["melbor"], || {
    walk("Library");
    cmd("examine tracks");
    while !carry("frayed scroll") { rest(); cmd("reach into hole"); }
    cmd("gnusto gondar spell");
});

// A dream in the bed shows the button.
task("vaxum", ["castle"], || {
    walk("Bedroom");
    wait_until(|| peek(19) >= 0);
    rest();
    cmds("examine post; press button; get gold leaf scroll; gnusto vaxum spell");
});

task("exex", ["castle"], || {
    walk("Dungeon");
    cmds("open door; n; read writings; move block; e");
    take("stained scroll", "stained scroll");
    cmd("gnusto exex spell");
});

// Only the turtle, once fast, gets past the machines to the scroll.
task("kulcad", ["exex"], || {
    walk("Beach");
    refreshed(|| {
        cmds("learn nitfol; nitfol turtle; turtle, follow me; nw; n; e; u; learn exex; exex turtle");
        cmds("turtle, se and get scroll then nw; get brittle scroll");
    }, || carry("brittle scroll"));
    // Nobody can sleep in the noise up there.
    cmd("d");
});

// Global 119 is set while the adventurer shows in the mirror. He follows a friend, though he
// sometimes lags or strays, and only he sees through the illusion of the door.
task("adventurer", ["zifmia", "vaxum"], || {
    take("beautiful, ornamented egg", "egg");
    walk("Hall of Mirrors Four");
    refreshed(|| {
        cmds("learn zifmia; learn vaxum");
        while peek(119) == 0 { cmd("wait"); }
        cmds("zifmia adventurer; vaxum adventurer; show egg to adventurer");
        while !flag("simple wooden door", 12) {
            befriend();
            walk("#44");
            walk("Guarded Door");
            if here("#44") { cmd("adventurer, open door"); }
        }
        // He stops for the egg.
        cmds("drop egg; n");
        take("badly worn pencil", "pencil");
        take("#6", "map");
    }, || carry("#6"));
});

// Lines on the map open passages, and the terror must not find one out.
task("guncho", ["adventurer"], || {
    must(|| walk("Dungeon"), || carry("#6") && carry("badly worn pencil"));
    cmds("D; draw line from F to P; wait; erase line between B and R; erase line between M and V");
    cmds("draw line from B to J; E; SE; SE; SW; drop map; drop pencil");
    wait_until(|| carry("powerful scroll"), "get scroll");
    cmds("ne; nw; nw; w; u; u");
});

task("krill", ["guncho", "kulcad", "gondar"], || {
    take("brittle scroll", "brittle scroll");
    walk("Junction");
    refreshed(|| {
        cmds("learn vaxum; learn gondar; e; e; kulcad stairs; izyuk myself; e; gondar dragon; vaxum being");
        cmd("guncho krill");
    }, || won());
});

solve();
