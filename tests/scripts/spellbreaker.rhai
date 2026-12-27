// Spellbreaker
//
// Every task starts from anywhere with the spell book and the glowing burin in hand, and everything
// else in the zipper once it is found.

story("e274e4ea6da1224eeb1ad2050bf55c3998426b4de49daa2d04f0fccbd9f987ae");
player("#52");
win("pc=92fe");
// The dead are sent to the boneyard.
lose(|| holds("prompt=b4bd") && !won() || in_room("Boneyard"));

// Magic fails at random, so a spell is learned and cast until it has worked.
fn learn(spell, copies) {
    while prop(spell + " spell", 27) < copies { cmd("learn " + spell); }
}
fn learn(spell) { learn(spell, 1); }
fn attempt(spell, target) {
    learn(spell);
    cmd(spell + " " + target);
}
fn cast(spell, target, worked) {
    while !worked.call() { attempt(spell, target); }
}
// Each cube has its own number, which is written on it.
fn cube(n) {
    ["#238", "#100", "#169", "#235", "#85", "#134", "#44", "#222", "#86", "#215", "#92", "#224"][n - 1]
}
fn hold(n) { take(cube(n), "" + n + if within(cube(n), "zipper") { " from zipper" } else { "" }); }
fn mark(n) {
    take(cube(n), "cube");
    cmd(`write ${n} on cube`);
}
// A cube takes the player to its own room, from which no other cube works.
fn enter(n, place) {
    if in_room(place) { return; }
    hold(n);
    cast("blorple", "" + n, || in_room(place));
    rest();
}
fn inscribe(spell) { while !within(spell + " spell", "spell book") { cmd("gnusto " + spell); } }
// Fatigue makes learning fail.
fn rest() { while peek(15) >= 0 { cmd("sleep"); } }
// Fatigue also makes the load limit shrink.
fn take(object, words) {
    while !carry(object) {
        cmd("get " + words);
        if !carry(object) { rest(); }
    }
}
// The zipper holds any load.
fn pack() { cmds("put all in zipper; get spell book; get magic burin"); }

task("cube 1", [], || {
    // The guildmasters turn into newts and the shadowy figure leaves by the south door.
    cmds("z; z; z; z; s; get bread; s");
    cast("lesoch", "", || flag("cloud of orange smoke", 12));
    cmds("get cube; write 1 on cube");
    enter(1, "Packed Earth");
    while !flag("magic burin", 8) { cmd("frotz burin"); }
});

// The way down leads into the air, where a roc usually catches the falling. With the ground close, go back and try again.
task("caskly", ["cube 1"], || {
    enter(1, "Packed Earth");
    while !in_room("In Roc Nest") {
        if in_room("Packed Earth") {
            learn("blorple");
            cmd("d");
        } else if in_room("Midair") && peek(117) in 1..3 {
            cmd("blorple 1");
        } else {
            cmd("z");
        }
    }
    cmd("get stained scroll");
    inscribe("caskly");
});

task("zipper", ["cube 1"], || {
    enter(1, "Packed Earth");
    cmds("e; s; get zipper; open zipper; reach in zipper; look in zipper; get flimsy scroll");
});

task("throck", ["cube 1"], || {
    enter(1, "Packed Earth");
    cmds("s; get dirty scroll");
    inscribe("throck");
});

// The flimsy scroll stops time with the avalanche overhead.
task("cube 2", ["caskly", "zipper"], || {
    enter(1, "Packed Earth");
    cmds("s; u");
    while would("z", || true) { cmd("z"); }
    cmds("cast girgol; u; u; u; u; get coin; w");
    while !carry("#100") {
        attempt("caskly", "hut");
        cmd("get cube");
    }
    cmds("write 2 on cube; e");
    pack();
});

// The weed, once grown, gives the ogre a sneezing fit.
task("cube 3", ["cube 2", "throck"], || {
    enter(2, "Soft Room");
    cmd("s");
    wait_until(|| carry("weed"), "pull weed");
    enter(1, "Packed Earth");
    cmd("w");
    // The ogre soon loses his patience, so the first throck must work.
    when_lucky("n; plant weed; throck weed", || would("d", || in_room("Ogre Lair")), "throck zipper", || {
        rest();
        learn("throck");
    });
    cmds("d; get dusty scroll; get gold box; u; s");
    inscribe("espnis");
    cmds("open box; get cube; write 3 on cube");
    pack();
});

task("liskon", ["cube 3"], || {
    enter(3, "Water Room");
    cmd("get bread from zipper");
    learn("blorple");
    cmds("drop all except bread; s; drop bread; get cube; get bottle");
    enter(3, "Water Room");
    cmds("get spell book; open bottle; get damp scroll");
    inscribe("liskon");
    cmds("get all; n");
    pack();
});

// The way through the pipe is narrow and dark.
task("cube 4", ["liskon"], || {
    enter(3, "Water Room");
    cmds("n; get bottle from zipper");
    rest();
    cast("liskon", "me", || peek(78) == 1);
    while !flag("bottle", 8) { cmd("frotz bottle"); }
    learn("blorple");
    cmds("drop all except bottle; get 3; enter outflow pipe; w; get cube; w; climb out of pipe; blorple 3; n; get all");
    cmd("write 4 on cube");
    pack();
    wait_until(|| peek(78) == 0);
});

// The idol lives for a few turns. The jaw stays open if it turns back to stone in the middle of a yawn.
fn alive() { flag("rodent idol", 31) }
fn doze() {
    cmd("espnis idol");
    while alive() { cmd("z"); }
}
task("cube 5", ["liskon"], || {
    enter(1, "Packed Earth");
    cmds("e; n");
    // The shrunken serpent leaves the way north open.
    while !would("n", || in_room("North of Serpent")) { attempt("liskon", "serpent"); }
    cmds("n; n");
    while peek(122) == 0 || alive() {
        if !alive() {
            rest();
            learn("espnis");
            attempt("malyon", "idol");
        } else if would(doze, || peek(122) == 1) {
            doze();
        } else {
            cmd("z");
        }
    }
    cmds("climb idol; get cube; d; write 5 on cube");
    pack();
});

task("tinsot", ["cube 5"], || {
    enter(5, "Air Room");
    cmds("n; get white scroll");
    inscribe("tinsot");
});

task("carpet", ["cube 5"], || {
    enter(5, "Air Room");
    cmds("w; e; examine blue carpet; get coin from zipper; point at blue carpet; buy blue carpet; offer 300; offer 400; offer 500");
    // The merchant hands over the wrong carpet. Thieves rob whoever sleeps outside in the bazaar.
    cmds("get blue carpet; w");
    pack();
});

// Two layers of ice block the drain, the oubliette fills, and a floe carries the player up to the trap door.
// The water ruins an unprotected book, so both castings must work without another look at it.
fn dungeon(place) {
    if !["Dungeon", "Dungeon East End", "#246", "Guard Tower"].some(|room| in_room(room)) {
        enter(3, "Water Room");
        cmd("n");
        while !flag("trap door", 21) { cmd("rezrov trap door"); }
        when_lucky(|| cmds("put spell book in zipper; close zipper; tinsot channel; tinsot water"),
            || here("ice floe"), "tinsot zipper", || {
            while peek(44) < 1 { attempt("tinsot", "channel"); }
            learn("tinsot", 2);
        });
        cmd("stand on ice floe");
        wait_until(|| peek(119) == 4);
        cmds("u; open zipper");
        pack();
    }
    rest();
    walk(place);
}

task("cube 6", ["tinsot"], || {
    dungeon("Dungeon");
    mark(6);
    pack();
});

task("snavig", ["tinsot"], || {
    dungeon("#246");
    while !flag("#107", 21) { cmd("rezrov cabinet"); }
    take("moldy book", "moldy book");
    cast("caskly", "moldy book", || !flag("moldy book", 6));
    cmd("read moldy book");
    inscribe("snavig");
});

task("cube 7", ["tinsot", "carpet"], || {
    dungeon("Guard Tower");
    cmds("get blue carpet from zipper; drop blue carpet; sit on blue carpet; u; w; w; w; w; d; get off carpet; get cube");
    cmds("sit on blue carpet; u; e; e; e; e; d; get off carpet; get blue carpet; d; write 7 on cube");
    pack();
});

// The spell cannot be learned again under water. Cubes in hand make magic more reliable.
task("cube 8", ["snavig"], || {
    enter(3, "Water Room");
    cmd("drop magic burin");
    for n in [1, 2, 4, 5, 6, 7] { if within(cube(n), "zipper") { hold(n); } }
    let dive = || {
        cmds("put spell book in zipper; close zipper; drop zipper; s; get 3; snavig grouper; d");
        for i in 0..8 { if peek(177) == 161 { cmd("z"); } }
        cmds("get all; get cube; u");
    };
    when_lucky(dive, || carry(cube(3)) && carry(cube(8)), "snavig zipper", || {
        rest();
        learn("blorple", 2);
        learn("snavig");
    });
    enter(3, "Water Room");
    cmds("get magic burin; write 8 on cube; get zipper; open zipper; n");
    pack();
});

task("cube 9", ["cube 4"], || {
    enter(4, "Changing Room");
    cmds("n; get compass rose");
    enter(4, "Changing Room");
    cmds("w; put compass rose in carving; get compass rose; n; touch nw rune with rose; nw; touch w rune with rose; w; touch ne rune with rose; ne");
    while !would("w", || in_room("#119")) { cmd("rezrov alabaster"); }
    cmds("w");
    mark(9);
    pack();
});

// The green rock carries the player over a grid while the brown rock slides away from it.
fn rides() { ["n", "ne", "e", "se", "s", "sw", "w", "nw"].map(|way| "rock, " + way) }
fn met() { peek(73) == peek(212) }
fn can_meet(moves) {
    if met() { return true; }
    if moves == 0 { return false; }
    let from = peek(73);
    rides().some(|ride| would(ride, || peek(73) != from && can_meet(moves - 1)))
}
task("cube 10", ["cube 8", "cube 9"], || {
    enter(8, "Light Room");
    cmd("w");
    wait_until(|| here("lava fragment"));
    cast("tinsot", "fragment", || !flag("lava fragment", 6));
    cmd("get fragment");
    enter(9, "No Place");
    cmds("s; give fragment to green rock; sit on green rock");
    let limit = 1;
    while !can_meet(limit) { limit += 1; }
    while !met() {
        limit -= 1;
        choose(rides(), || can_meet(limit));
    }
    cmds("jump to brown rock");
    mark(10);
    pack();
});

// A visitor among the grues has to look like one until the way back up is reached.
task("cube 11", ["cube 10"], || {
    enter(10, "Dark Room");
    cmd("d");
    pack();
    cmds("drop magic burin; close zipper; drop zipper");
    let visit = || {
        cmds("drop spell book; d; snavig grue; d; climb pillar; get cube; d; u; u");
        while peek(177) != 0 { cmd("z"); }
    };
    when_lucky(visit, || carry(cube(11)) && in_room("Dark Cave"), "snavig zipper", || {
        rest();
        learn("snavig");
    });
    cmds("get all; open zipper; write 11 on cube");
    pack();
});

// The way that is closed in a cube's own room leads to the gold box if that cube was the last in it.
task("cube 12", ["cube 11"], || {
    enter(11, "Fire Room");
    hold(10);
    cmds("n; get gold box from zipper; put 10 in gold box; get 10; throw gold box at outcropping");
    enter(10, "Dark Room");
    cmds("u; get gold box");
    mark(12);
    pack();
});

task("key", ["cube 7"], || {
    enter(7, "String Room");
    cmds("s; ask belboz about me");
    // Which question Belboz asks.
    cmd(["barsap", "barbel", "gustar", "dimithio", "forburn", "berknip"][peek(137) - 1]);
    pack();
});

// Nobody comes back from the past.
task("shadow", ["cube 12", "cube 6", "key"], || {
    enter(9, "No Place");
    cmds("e");
    while !would("n", || in_room("Outer Vault")) { cmd("rezrov door"); }
    learn("blorple", 2);
    learn("jindak");
    cmds("put all in zipper; get spell book; n; jindak");
    // One cube of the twelve is real, and only leads out once the piles have been tested.
    let real = 1;
    while !would("get x" + real + "; blorple x" + real, || in_room("Sand Room")) { real += 1; }
    cmds("get x" + real + "; blorple x" + real + "; d; get key from zipper; unlock cabinet with key; open cabinet; get vellum scroll");
    learn("blorple", 3);
    cmds("put spell book in cabinet; close cabinet; lock cabinet with key; rezrov door; blorple x" + real);
    // The sack in the flooding ruins takes the place of the zipper, which has to be left as it will be found.
    cmds("u; open sack; get flimsy scroll; get magic burin from zipper; copy flimsy scroll to vellum scroll; get sack");
    cmds("empty zipper into sack; put flimsy scroll in zipper; close zipper; drop zipper; get 12; blorple 12");
    cmds("e; z; z; z; get knife; z; z; z; z; z; z");
    // Something else must take the place of the magic cube while time stands still.
    cmds("cast girgol; get 12; put sack in tesseract");
});

solve();
