// Zork III
//
// Every task starts from anywhere and leaves everything but a light behind. The first three deaths
// only move the player to the Endless Stair and scatter their belongings. Death in the year 776 is
// final.

story("62ced461c650265ea55b17e7f0e368724e0b43bf92af6f1a3d566e82c7608be2");
win("pc=bac1");
avoid(|| peek(120) > 0 || (ended() && !won()), ["wait", "look", "inventory"]);

/// Most rooms are dark. The lamp turns up at the Endless Stair after a death.
fn walk_lit(place) {
    if here("torch") { cmd("get torch"); }
    if !carry("torch") {
        fetch("#198", "lamp");
        if !lit("#198") { cmd("light lamp"); }
    }
    walk(place);
}

fn collect(object, word) {
    while !carry(object) {
        walk_lit(object);
        cmd("get " + word);
    }
}

/// Bring an object from the lake to a shore with the first dive that the current, a fish and a roc
/// allow. The cold kills in the eighth turn. The water takes everything but the amulet.
fn swim(object, word, ashore, way) {
    let dives = [];
    for search in ["", "look; ", "look; look; "] {
        for grab in [`get ${word}`, `get ${word}; get ${word}`] {
            for rise in ["u; ", ""] { dives.push(`jump lake; d; ${search}${grab}; ${rise}${way}`); }
        }
    }
    while !choose(dives, || carry(object) && in_room(ashore)) { cmds(`jump lake; d; u; ${way}`); }
}

/// The table sends the player to the room its indicator shows, then brings them back.
fn table(sign) {
    wait_until(|| peek(15) == sign);
    cmd("touch table");
}

/// The figure's strength is global 44, and at 1 its hood comes off. Duel only when that will work
/// without dodging a blow.
/// It blocks the exit in global 36, where 29 is west. The sword leaves its rock at the first meeting.
fn duel() {
    if !within("sword", "#196") { collect("sword", "sword"); }
    let fight = || while here("hooded figure") && peek(44) != 1 { cmd("kill figure with sword"); };
    while !carry("hood") {
        if here("hooded figure") {
            if peek(44) == 1 { cmd("remove hood"); }
            else if would(|| { avoid(|| false, []); fight.call(); }, || here("hooded figure") && peek(44) == 1) { fight.call(); }
            else { cmd(if peek(36) == 29 { "sw" } else { "w" }); }
        } else if room() == "Land of Shadow" { cmd("wait"); }
        else { walk_lit("#76"); }
    }
    if carry("sword") { cmd("drop sword"); }
    collect("cloak", "cloak");
}

/// A robot may carry the machine back to its museum.
fn board() {
    while !within("cretin", "gold machine") {
        let machine = here("gold machine");
        if in_room("Jewel Room") { cmd(if machine { ["get in machine"] } else { ["open stone door", "w"] }); }
        else if in_room("Museum Entrance") { cmd(if machine { ["open stone door", "push golden machine east"] } else { ["open wooden door", "n"] }); }
        else { cmds("open wooden door; push golden machine south"); }
    }
}

/// Do something that others may do before or after, and leave everything but the light.
fn trip(errand) {
    errand.call();
    cmd(if carry("torch") { "drop all but torch" } else { "drop all but lamp" });
}

/// The earthquake opens the way to the museum. Global 60 is set when it has.
fn enter_museum() {
    walk_lit("Creepy Crawl");
    wait_until(|| peek(60) == 1);
}

// The earthquake breaks the aqueduct from move 71, and only the amulet leaves time enough before the
// key. One crossing brings the torch and the can.
task("key", [], || trip(|| {
    if !in_room("Lake Shore") {
        walk_lit("Lake Shore");
        cmds("turn off lamp; drop lamp");
    }
    cmds("jump lake; w; s; get torch");
    let home = || in_room("Scenic Vista");
    table(2);
    cmd("get can");
    wait_until(home);
    table(3);
    cmd("drop torch");
    wait_until(home);
    cmd("n");
    swim("Frobozz Magic Grue Repellent", "can", "Southern Shore", "s");
    cmds("s; spray repellant on myself; s; e; get key; move cover; d; n; n; n");
    fetch("torch");
}));

// The man at the cliff trades the staff for the chest.
task("staff", ["key"], || trip(|| {
    walk_lit("Cliff Ledge");
    wait_until(|| peek(29) == 1);
    cmd("tie chest to rope");
    wait_until(|| peek(22) == 1);
    cmds("grab rope; get chest");
}));

// The sailor passes only once. Global 6 is set while he does.
on("sailor", || in_room("Flathead Ocean") && peek(6) == 1 && holder("vial") == "", || cmds("hello sailor; get vial"));
task("vial", ["key"], || trip(|| {
    if holder("vial") == "" { walk_lit("Flathead Ocean"); }
    wait_until(|| holder("vial") != "");
}));

// The old man opens the door for a piece of waybread.
task("door", ["key"], || trip(|| {
    collect("piece of waybread", "bread");
    while peek(67) != 1 {
        walk_lit("Engravings Room");
        cmds(if here("old man") { "wake up old man; give bread to old man" } else { "sw; ne" });
    }
}));

task("hood", ["key"], || trip(|| duel()));

task("amulet", [], || trip(|| {
    walk_lit("Lake Shore");
    cmd("drop all");
    swim("golden amulet", "amulet", "Lake Shore", "n");
}));

task("beam", ["staff", "door"], || trip(|| {
    collect("chest", "chest");
    walk_lit("Engravings Room");
    cmds("open door; n; n; drop chest");
}));

// Each command typed near the guards of 776 risks one coming in, whatever the command is.
// Leave the present only when the visit will go well.
task("ring", ["key"], || trip(|| {
    enter_museum();
    walk_lit("#101");
    let visit = || {
        cmd("press button");
        wait_until(|| peek(50) == 0);
    };
    when_lucky(visit, || !ended(), "get out of golden machine", || { board(); cmd("set dial to 776"); });
    cmds("get ring; open door; w; open wooden door; n; lift seat; hide ring under seat");
    cmds("get in golden machine; set dial to 948; press button; get out of golden machine");
    cmds("lift seat; open wooden door; s; open stone door; e; get all; w");
}));

task("book", ["key"], || trip(|| {
    enter_museum();
    walk_lit("#201");
    cmds("d; press south wall");
    cmds("e; s; e; e; press south wall; get book; press south wall; press west wall; again; e; e");
    cmds("n; n; n; n; press east wall; w; s; s; s; s; e; e; n; n; n; press west wall; n; w");
    cmds("press south wall; e; e; s; s; s; w; w; n; press east wall; w; w; w; n; n; w; n");
    cmds("press east wall; again; again; s; press south wall; n; e; e; s; press south wall; w");
    cmds("press west wall; again; s; w; press north wall; again; again; w; n; u");
}));

solve();

// The Dungeon Master looks for all of these.
fetch_all([["torch", "torch"], ["hood", "hood"], ["cloak", "cloak"], ["strange key", "key"], ["wooden staff", "staff"], ["vial", "vial"], ["very ancient book", "book"], ["golden ring", "ring"], ["golden amulet", "amulet"]]);
walk("Button Room");
cmds("press button; n; n; n; raise short pole; press white panel; again");
cmds("lower short pole; push pine panel; n; open vial; drink liquid; n; n; n; knock on door; n");
cmds("e; n; n; read book; turn dial to 4; press button; dungeon master, wait; s");
cmds("open cell door; s; dungeon master, turn dial to 8 and press button");
cmds("unlock bronze door with key; open it; s");
