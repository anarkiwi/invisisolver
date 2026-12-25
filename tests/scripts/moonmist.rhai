// moonmist
story("fef340b8dbbdf86a699285806f99b3ae00dd8d44f0394de31811256ead69d539");
win("pc=b313");
lose(|| holds("prompt=ee3b"));

fn asked() { holds("prompt=a170") }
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

fn hidden(object) { holds(`set=${object},13`) }

fn search_for(object, command) {
    while hidden(object) { cmd(command); }
    if !carry(object) { cmd("get " + object); }
}

/// Take things hidden in a container in a private room, leaving while its owner is there.
fn ransack(room, owner, container, things) {
    for thing in things {
        while !carry(thing) {
            if here(owner) {
                travel("new great hall", "new great hall");
                cmd("wait 10 minutes");
            }
            travel(room, room);
            if !here(owner) { cmd(if hidden(thing) { "look in " + container } else { "get " + thing }); }
        }
    }
}

/// Search the floor of a room until a small object turns up there, and take it.
fn sweep(object, word, hall) {
    travel(hall, hall);
    while !within(object, hall) { cmd("search floor"); }
    take(object, "get " + word);
}

fn second_clue(owner) {
    take("second clue", owner + ", give clue to me");
    cmd("examine second clue");
}

fn lantern() {
    travel("kitchen", "kitchen");
    cmds("get lantern; turn lantern on");
}

fn open_passage() {
    travel("my room", "your bedroom");
    cmds("examine wall mirror; pull switch");
}

fn drop_clues() {
    for clue in ["first clue", "second clue", "third clue", "fourth clue"] {
        if carry(clue) { cmd("drop " + clue); }
    }
}

fn arrest(person, name) {
    while !here(person) { cmd("wait 5 minutes"); }
    off("answer");
    cmd("arrest " + name);
}

fn yellow_case() {
    second_clue("jack");
    lantern();
    travel("tower", "old great hall");
    walk("fighting deck");
    cmds("look in bell; get third clue; read third clue");
    travel("dungeon", "dungeon");
    cmds("examine maiden; enter maiden; open coffin; get fourth clue; read fourth clue");
    drop_clues();
    cmd("enter maiden");
    travel("basement", "basement");
    cmds("look; remove bricks; enter hole; examine skeleton; get necklace; out");
    open_passage();
    cmd("e");
    walk("Iris's entrance");
    cmds("get all; look in blowgun; examine costume; s; w");
    sweep("tiny red jewel", "jewel", "drawing room");
    travel("tamara's room", "Tamara's bedroom");
    cmds("look in jewelry case; get earring; insert jewel in earring; look under bed");
    while !carry("Tamara's receipt") && !here("#178") { cmd("look under bed"); }
    if carry("Tamara's receipt") { cmd("examine receipt"); }
    arrest("#178", "tamara");
}

fn red_case() {
    second_clue("vivien");
    travel("chapel", "chapel");
    cmds("search window; get third clue; examine third clue");
    travel("courtyard", "courtyard");
    cmds("e; e; dig ground; get fourth clue; examine fourth clue");
    drop_clues();
    cmds("w; w");
    travel("foyer", "foyer");
    cmds("look in umbrella stand; get cane; examine cane; remove paint");
    lantern();
    sweep("tiny red jewel", "jewel", "drawing room");
    travel("tower", "old great hall");
    walk("first-floor corridor");
    cmds("examine crest; remove crest; play tape");
    open_passage();
    cmd("e");
    while within("ghost", "stone") { cmd("wait 10 minutes"); }
    while !here("ghost") { walk("ghost"); }
    cmd("talk to ghost");
    walk("Jack's landing");
    cmd("ne");
    arrest("#112", "jack");
}

fn green_case() {
    second_clue("jack");
    travel("game room", "game room");
    cmds("examine rhino head; get eye; drop eye; get third clue; examine third clue");
    lantern();
    open_passage();
    cmd("e");
    walk("dead end");
    cmds("get fourth clue; examine fourth clue");
    walk("your entrance");
    cmd("w");
    travel("office", "office");
    cmds("get inkwell; examine inkwell");
    drop_clues();
    sweep("contact lens", "lens", "new great hall");
    ransack("Wendish's bedroom", "#85", "kit", ["small plastic box", "ghost costume"]);
    cmd("examine costume");
    travel("library", "library");
    search_for("lab notebook", "search room");
    cmd("read notebook");
    travel("Wendish's bedroom", "Wendish's bedroom");
    arrest("#85", "wendish");
}

fn blue_case() {
    second_clue("jack");
    lantern();
    cmds("get aerosol; w; examine rack; get bottle; examine bottle; drop bottle");
    travel("sitting room", "sitting room");
    cmds("examine piano; get music; read music; drop music");
    travel("new great hall", "new great hall");
    cmds("examine suit; look in suit; get third clue; read third clue");
    drop_clues();
    travel("tower", "old great hall");
    walk("fighting deck");
    cmds("examine bell; look in bell; get skull");
    sweep("contact lens", "lens", "new great hall");
    ransack("Vivien's bedroom", "#106", "wooden box", ["small plastic box", "Vivien's diary", "ghost costume"]);
    cmds("read diary; examine costume");
    travel("Vivien's bedroom", "Vivien's bedroom");
    arrest("#106", "vivien");
}

cmds("examine gate; press dragon; sir erik smith; yes; yellow; yes; enter; yes");
cmds("follow tamara; curtsey to jack; follow tamara; follow tamara; yes; yes");
cmds("follow tamara; follow tamara");
while !within("your luggage", "your bed") { cmd("yes"); }
cmds("yes; n; remove clothes; take bath; s; dress for dinner; look in drawer");
travel("dining room", "dining room");
on("answer", || asked(), || { while asked() { cmd("yes"); } });
cmd("yes");
while clock() < 20 * 60 { cmd("wait 5 minutes"); }
cmd("eat dinner");
while !carry("first clue") { cmds("wait 1 minute; look under punchbowl"); }
cmd("examine clue");
while !within("voice", "stone") { cmd("wait 1 minute"); }

switch peek(53) {
    1 => yellow_case(),
    2 => red_case(),
    3 => blue_case(),
    4 => green_case(),
}
