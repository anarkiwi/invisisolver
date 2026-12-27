// Moonmist
//
// The favourite colour picks one of four crimes. Each has a hidden treasure, a ghost, a piece of
// evidence and a culprit. The clues of the treasure hunt only tell where to look.

story("fef340b8dbbdf86a699285806f99b3ae00dd8d44f0394de31811256ead69d539");
player("#42");
win("pc=b313");
lose(|| holds("prompt=ee3b"));

fn questioned() { peek(192) != 0 }

fn travel(name, room) {
    while !in_room(room) {
        if questioned() { cmd("yes"); }
        cmd("go to " + name);
    }
}

fn take(object, command) {
    while !carry(object) { cmd(command); }
}

fn hidden(object) { flag(object, 13) }

fn search_for(object, command) {
    while hidden(object) { cmd(command); }
    if !carry(object) { cmd("get " + object); }
}

/// Find a ghost costume in a container in a private room, below other things that have to be taken
/// first. Leave while the owner is there.
fn ransack(room, owner, container, things) {
    while hidden("ghost costume") {
        if here(owner) {
            travel("new great hall", "new great hall");
            cmd("wait 10 minutes");
        }
        travel(room, room);
        if here(owner) { continue; }
        for thing in things { if !hidden(thing) && !carry(thing) { cmd("get " + thing); } }
        if !here(owner) { cmd("look in " + container); }
    }
}

/// Go after the culprit and make the arrest.
fn arrest(person, name) {
    while !here(person) {
        try { walk(person); } catch { cmd("wait 5 minutes"); }
    }
    cmd("arrest " + name);
}

task("arrival", [], || {
    cmds("examine gate; press dragon; sir erik smith; yes; yellow; yes; enter; yes");
    cmds("follow tamara; curtsey to jack; follow tamara; follow tamara; yes; yes");
    cmds("follow tamara; follow tamara");
    while !within("your luggage", "your bed") { cmd("yes"); }
    cmd("yes");
});

// The treasure hunt begins with the voice at the end of the dinner.
task("dinner", ["arrival"], || {
    cmds("n; remove clothes; take bath; s; dress for dinner; look in drawer");
    travel("dining room", "dining room");
    on("answer", || holds("prompt=a170") && !won(), || cmd("yes"));
    cmd("yes");
    while clock() < 20 * 60 { cmd("wait 5 minutes"); }
    cmd("eat dinner");
    while !carry("first clue") { cmds("wait 1 minute; look under punchbowl"); }
    cmd("examine clue");
    while !within("voice", "stone") { cmd("wait 1 minute"); }
});

solve();

/// Enter the secret passage behind the wall mirror.
fn passage() {
    travel("my room", "your bedroom");
    if !flag("secret passage", 17) { cmds("examine wall mirror; pull switch"); }
    cmd("e");
}

fn yellow_case() {
    task("treasure", [], || {
        travel("basement", "basement");
        cmds("look; remove bricks; enter hole; examine skeleton");
        if !won() { cmd("out"); }
    });
    task("ghost", [], || {
        passage();
        walk("Iris's entrance");
        cmds("get ghost costume; examine costume");
        if !won() { walk("your bedroom"); }
    });
    task("evidence", [], || {
        while !carry("Tamara's receipt") {
            travel("tamara's room", "Tamara's bedroom");
            if here("#178") { travel("new great hall", "new great hall"); } else { cmd("look under bed"); }
        }
        cmd("examine receipt");
    });
    task("culprit", ["evidence"], || arrest("#178", "tamara"));
}

fn red_case() {
    task("treasure", [], || {
        travel("foyer", "foyer");
        cmds("look in umbrella stand; get cane; examine cane; remove paint");
    });
    task("evidence", [], || {
        travel("tower", "old great hall");
        walk("first-floor corridor");
        cmds("examine crest; remove crest; play tape");
    });
    task("ghost", [], || {
        passage();
        while within("ghost", "stone") { cmd("wait 10 minutes"); }
        while !here("ghost") { walk("ghost"); }
        cmd("talk to ghost");
        if !won() { walk("your bedroom"); }
    });
    // Late at night Jack sleeps behind a locked door. A dark secret passage leads to his bedroom.
    task("culprit", ["evidence"], || {
        while !here("#112") && !within("#112", "master bedroom") {
            try { walk("#112"); } catch { cmd("wait 5 minutes"); }
        }
        if !here("#112") {
            walk("kitchen");
            cmds("get lantern; turn lantern on");
            passage();
            walk("Jack's landing");
            cmd("ne");
        }
        arrest("#112", "jack");
    });
}

fn green_case() {
    task("treasure", [], || {
        travel("new great hall", "new great hall");
        travel("office", "office");
        cmds("get inkwell; examine inkwell");
    });
    task("ghost", [], || {
        ransack("Wendish's bedroom", "#85", "kit", ["small plastic box"]);
    });
    task("evidence", [], || {
        travel("library", "library");
        search_for("lab notebook", "search room");
        cmd("read notebook");
    });
    task("culprit", ["evidence"], || arrest("#85", "wendish"));
}

fn blue_case() {
    task("treasure", [], || {
        travel("tower", "old great hall");
        walk("fighting deck");
        cmd("examine bell");
    });
    // The box gives up the costume last.
    task("ghost and evidence", [], || {
        ransack("Vivien's bedroom", "#106", "wooden box", ["small plastic box", "Vivien's diary"]);
        if !won() { cmd("read diary"); }
    });
    task("culprit", ["ghost and evidence"], || arrest("#106", "vivien"));
}

switch peek(53) {
    1 => yellow_case(),
    2 => red_case(),
    3 => blue_case(),
    4 => green_case(),
}

solve();
