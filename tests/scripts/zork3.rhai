// Zork III
//
// The first three deaths only move the player to the Endless Stair and scatter their belongings,
// so every task below can start again from anywhere. Death in the year 776 is final.

win("pc=bac1");
avoid(|| peek(120) > 0 || (ended() && !won()), ["wait", "look", "inventory"]);

/// Most rooms are dark. The lamp turns up at the Endless Stair after a death.
fn walk_lit(place) {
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

fn at_lake() {
    for place in ["Lake Shore", "Western Shore", "Southern Shore", "On the Lake", "Underwater"] {
        if in_room(place) { return true; }
    }
    false
}

/// Bring an object from the lake to a shore. Entering the water drops everything but the amulet.
/// Global 18 counts turns in the cold. The eighth kills, and landing resets it.
fn swim(object, word, ashore, way) {
    while !(carry(object) && in_room(ashore)) {
        let spot = holder(object);
        if at_lake() {
            if in_room("Underwater") {
                cmd(if carry(object) || peek(18) > 6 { "u" } else { "get " + word });
            } else if in_room("On the Lake") {
                cmd(if carry(object) { way } else if peek(18) > 4 { "w" } else { "d" });
            } else {
                cmd("jump lake");
            }
        } else if !carry(object) && spot != "" && spot != "Underwater" {
            collect(object, word);
        } else {
            walk_lit("Lake Shore");
            if lit("#198") && carry("#198") { cmd("turn off lamp"); }
            cmd("drop all");
            if here(object) { cmd("get " + word); }
        }
    }
}

/// The table sends the player to the room its indicator shows, then brings them back.
fn table(sign) {
    wait_until(|| peek(15) == sign);
    cmd("touch table");
}

/// The figure's strength is global 44, and at 1 its hood comes off. Duel only when that will work.
/// It blocks the exit in global 36, where 29 is west.
fn duel() {
    let fight = || while here("hooded figure") && peek(44) != 1 { cmd("kill figure with sword"); };
    while !carry("hood") {
        if here("hooded figure") {
            if peek(44) == 1 { cmd("remove hood"); }
            else if would(fight, || here("hooded figure") && peek(44) == 1) { fight.call(); }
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

// The earthquake breaks the aqueduct from move 71, so cross it first.
cmds("get lamp; s; light lamp");
walk("Lake Shore");
cmds("turn off lamp; drop lamp");
cmds("jump lake; w");
cmds("s; get torch");
let home = || in_room("Scenic Vista");
table(2);
cmd("get can");
wait_until(home);
table(3);
cmd("drop torch");
wait_until(home);
cmds("n; jump lake");
swim("Frobozz Magic Grue Repellent", "can", "Southern Shore", "s");
cmds("s; spray repellant on myself; s; e; get key; move cover; d; n; n; n");
fetch("torch");

// The man at the cliff trades the staff for the chest, and the sailor leaves a vial.
fetch("piece of waybread", "bread");
walk("Cliff Ledge");
wait_until(|| peek(29) == 1);
cmd("tie chest to rope");
wait_until(|| peek(22) == 1);
cmds("grab rope; get chest; d; d; s");
wait_until(|| peek(6) == 1);
cmds("hello sailor; get vial");

while peek(67) != 1 {
    walk_lit("Engravings Room");
    cmds(if here("old man") { "wake up old man; give bread to old man" } else { "sw; ne" });
}
duel();
walk_lit("Lake Shore");
cmd("drop all");
swim("golden amulet", "amulet", "Lake Shore", "n");
// The Dungeon Master looks for all of these, the book and the ring. The rest is too heavy.
for item in [["torch", "torch"], ["hood", "hood"], ["cloak", "cloak"], ["strange key", "key"], ["wooden staff", "staff"], ["chest", "chest"], ["vial", "vial"]] {
    fetch(item[0], item[1]);
}

// The chest blocks the beam, and the earthquake opens the way to the museum.
collect("chest", "chest");
walk_lit("Engravings Room");
cmds("open door; n; n; drop chest");
wait_until(|| peek(60) == 1);
walk_lit("#101");

// Each command typed near the guards of 776 risks one coming in, whatever the command is.
// Leave the present only when the visit will go well.
let visit = || {
    cmd("press button");
    wait_until(|| peek(50) == 0);
};
loop {
    board();
    cmd("set dial to 776");
    if would(visit, || !ended()) { break; }
    cmd("get out of golden machine");
}
visit.call();
cmds("get ring; open door; w; open wooden door; n; lift seat; hide ring under seat");
cmds("get in golden machine; set dial to 948; press button; get out of golden machine");
cmds("lift seat; open wooden door; s; open stone door; e; get all; w; s; d; press south wall");
cmds("e; s; e; e; press south wall; get book; press south wall; press west wall; again; e; e");
cmds("n; n; n; n; press east wall; w; s; s; s; s; e; e; n; n; n; press west wall; n; w");
cmds("press south wall; e; e; s; s; s; w; w; n; press east wall; w; w; w; n; n; w; n");
cmds("press east wall; again; again; s; press south wall; n; e; e; s; press south wall; w");
cmds("press west wall; again; s; w; press north wall; again; again; w; n; u; n; w; n; n; w; w");
cmds("n; e; ne; n; press button; n; n; n; raise short pole; press white panel; again");
cmds("lower short pole; push pine panel; n; open vial; drink liquid; n; n; n; knock on door; n");
cmds("e; n; n; read book; turn dial to 4; press button; dungeon master, wait; s");
cmds("open cell door; s; dungeon master, turn dial to 8 and press button");
cmds("unlock bronze door with key; open it; s");
