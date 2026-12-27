// Stationfall
//
// Every task fetches the tools it needs. None ends beyond the elevator, which does not go to every
// level. Food and sleep are needs that may fall due at any point of the order.

story("55983c43da044e4b49206012c0fe536fbcd9aa1f291f60431d02b836e8cc9094");
player("#218");
win("pc=18042");
lose(|| holds("prompt=9391") && !won());

let words = #{
    "survival kit": "kit", "fusor-beam zapgun": "zapgun", "coin": "coin", "stick of ostrich nip": "nip",
    "reflective foil": "foil", "spray can": "can", "detonator": "detonator", "drill": "drill", "jammer": "jammer",
    "medium drill bit": "medium bit", "timer": "timer", "twenty-prong fromitz board": "twenty-prong board",
    "key": "key", "headlamp": "headlamp", "M-series hyperdiode": "m hyperdiode", "space suit": "suit", "Thermos bottle": "thermos",
};
// Things to pick up again whenever sleep, a fumble or Plato's stun ray knocks them loose.
let kept = [];
// Floyd takes things that lie around, and is nowhere while he explores. The lamp and the zapgun are
// needed after he has left for good.
let basics = ["survival kit", "headlamp", "fusor-beam zapgun"];
/// Carry these things and no other of the tools.
let tools = |items| {
    kept = basics;
    for item in words.keys() {
        if holder(item) == "it" && !items.contains(item) && !basics.contains(item) { cmd("drop " + words[item]); }
    }
    for item in items {
        wait_until(|| holder(item) != "Floyd" || here("Floyd"));
        fetch(item, words[item]);
        kept.push(item);
    }
};

/// Pick up one thing, and say whether there was one.
let gather = || {
    let loose = kept.filter(|item| !carry(item) && within(item, room()));
    if peek(72) == 0 || loose.is_empty() { return false; }
    cmd(if within("#218", "bed") { "stand up" } else { "get " + words[loose[0]] });
    true
};

/// The command for a meal in an open container at hand, or an empty string.
fn meal() {
    let meals = [
        ["blob of orange goo", "survival kit", "eat orange goo"], ["blob of gray goo", "survival kit", "eat gray goo"],
        ["blue soup", "Thermos bottle", "drink soup"],
    ].filter(|meal| within(meal[0], meal[1]) && flag(meal[1], 15) && carry("survival kit"));
    if meals.is_empty() { "" } else { meals[0][2] }
}

/// Global 125 is set while Plato attacks, and 215 once Floyd knows.
fn survive() {
    while peek(125) > 0 && here("Plato") { cmd(if peek(215) != 0 { "wait" } else { "Floyd, help me" }); }
}

on("react", || true, || {
    loop {
        // Global 72 is zero in the dark, and 78 is the charge of the headlamp. The lights fail after the
        // explosion, and Plato's attack never ends in the dark.
        let dark = peek(72) == 0 || ["hole", ""].contains(holder("explosive"));
        if peek(125) > 0 && here("Plato") {
            survive();
        } else if dark && peek(78) > 0 && carry("headlamp") && !flag("headlamp", 30) {
            cmd("turn on headlamp");
        } else if !dark && carry("headlamp") && flag("headlamp", 30) && flag(`#${peek(0)}`, 30) {
            // The battery is short.
            cmd("turn off headlamp");
        } else if here("hull welder") && peek(13) > 1 {
            // Global 13 counts its turns in a room. It strikes on the fourth and goes when the player does.
            let refuge = room();
            choose(["n", "s", "e", "w", "u", "d", "ne", "nw", "se", "sw"], || room() != refuge);
            survive();
            while gather.call() {}
            walk(refuge);
        } else if peek(128) > 0 && meal() != "" {
            cmd(meal());
        } else if !gather.call() {
            break;
        }
    }
});

// Global 128 is the level of hunger, which kills at level five. The game refuses food at level zero.
upkeep("food", || peek(128) >= 3, || {
    walk("Level Five");
    wait_until(|| peek(128) > 0);
    if holder("vacuum taffy") != "" {
        walk("Grocery");
        cmd("open bag");
        fetch("vacuum taffy", "taffy");
        cmd("eat taffy");
    } else if holder("cup of nectar") != "" {
        walk("Greasy Straw");
        cmds("look behind counter; get nectar; drink nectar");
    } else {
        throw "no more food";
    }
});

// Global 28 is the level of tiredness. At level five the player drops where they stand.
upkeep("sleep", || peek(28) >= 2, || {
    walk("Sick Bay");
    wait_until(|| peek(28) > 0);
    wait_until(|| peek(28) == 0, "lie down on bed; wait");
    cmd("stand up");
});

task("station", [], || {
    cmds("E; N; insert robot form in slot; type 3; S; E; open hatch; enter spacetruck");
    cmds("close hatch; sit in pilot seat; insert spacecraft form in slot");
    // The course chart gives the heading for the time on the chronometer.
    let offset = peek(151) / 50 - 132;
    cmd(`type ${offset * offset / 4 + 103}`);
    wait_until(|| peek(135) >= 6 || within("#66", "#168"));
    cmds("stand up; get kit; open kit; open thermos; open hatch; exit");
    kept = basics;
});

// The form that opens the village.
task("village", ["station"], || {
    walk("Printing Plant");
    cmds("open trash can; get crumpled form");
    walk("Laundry");
    cmds("open presser; put crumpled form in presser; close presser; turn on presser; open presser; get ironed form");
    walk("Commander's Quarters");
    cmds("look under bed; get stamp; validate ironed form; drop stamp");
    walk("East Connection");
    cmd("insert ironed form in slot");
});

task("headlamp", ["village"], || {
    walk("Field Office");
    cmds("get headlamp; wear headlamp");
});

// The rank that opens the armory.
task("rank", ["village"], || {
    walk("Shady Dan's");
    cmds("put id card in machine; turn on machine; type 9; get id card; put id card in pocket");
});

/// The balloon creature drifts to spores in its own or a neighbouring room.
fn lure(place) {
    walk(place);
    while !within("Arcturian balloon creature", place) {
        fetch("spray can", "can");
        walk(place);
        cmd("spray can");
    }
}

task("star", ["village"], || {
    tools.call(["spray can"]);
    walk("Pet Store");
    cmd("open cage");
    for place in ["Broadway", "Makeshift Connector", "East Connection", "Station Control", "South Junction",
                  "Level Five", "Level Four", "Level Three"] {
        lure(place);
    }
    walk("Chapel");
    cmds("open pulpit; turn switch");
    while !carry("seven-pointed star") {
        lure("Chapel");
        cmds("get leash; get star");
    }
    must("d; open star; get m hyperdiode", || carry("M-series hyperdiode"));
    cmd("drop star");
    tools.call([]);
    walk("Level Five");
});

task("detonator", ["star"], || {
    tools.call(["M-series hyperdiode"]);
    walk("Main Storage");
    cmds("get detonator; open detonator; get blackened hyperdiode; put m hyperdiode in detonator");
    kept = basics;
    walk("Level Five");
});

task("zapgun", ["rank"], || {
    while !in_room("Armory") {
        walk("End of Corridor");
        cmds("put id card in reader; N");
    }
    cmd("get zapgun");
    walk("Level Five");
});

// Only Floyd can reach into the heating chamber. Global 134 is set while he mourns Plato, until the
// player leaves him alone.
task("drill bit", ["station"], || {
    while within("medium drill bit", "heating chamber") {
        if peek(134) != 0 { walk("South Junction"); }
        walk("Robot Shop");
        cmd(if here("Floyd") { "Floyd, take medium drill bit" } else { "wait" });
    }
    fetch("medium drill bit", "medium bit");
});

task("hole", ["drill bit"], || {
    tools.call(["drill", "medium drill bit"]);
    walk("Commander's Quarters");
    cmds("get small bit; drop small bit; put medium bit in drill; drill hole in safe");
    tools.call([]);
});

task("coin", ["zapgun"], || {
    tools.call(["fusor-beam zapgun"]);
    walk("Loan Shark");
    cmd("shoot box with zapgun");
    tools.call(["coin"]);
});

task("ostrich nip", ["village"], || {
    walk("Pet Store");
    cmds("examine ceiling; open ceiling panel");
    fetch("stick of ostrich nip", "nip");
});

task("foil", ["village"], || {
    walk("Barbershop");
    cmd("break mirror");
    fetch("reflective foil", "foil");
});

/// The ostrich follows the nip.
fn lead_ostrich(place) {
    walk(place);
    while !within("ostrich", place) {
        fetch("stick of ostrich nip", "nip");
        walk("ostrich");
        walk(place);
    }
}

task("timer", ["coin", "ostrich nip"], || {
    tools.call(["coin", "stick of ostrich nip"]);
    walk("#148");
    for place in ["Trading Post", "Main Street", "South Connection", "South Junction", "East Junction", "North Junction", "The PX"] {
        lead_ostrich(place);
    }
    cmds("put coin in slot; press 6");
    while !within("timer", "The PX") {
        lead_ostrich("The PX");
        if here("ostrich") { cmd("scare ostrich"); }
    }
    tools.call(["timer"]);
});

// It lies in the dark.
task("jammer", ["headlamp"], || {
    tools.call(["twenty-prong fromitz board", "jammer"]);
    cmds("connect twenty-prong board to jammer; set jammer to 710");
    tools.call([]);
});

task("space suit", ["village"], || {
    walk("Casino");
    cmds("turn wheel; u; open locker");
    tools.call(["space suit"]);
    walk("Warehouse");
    tools.call([]);
});

// Frezone has to stay cold on the way from space to the safe. The station lights fail soon after the
// explosion, and the headlamp does not last.
task("explosion", ["space suit", "hole", "detonator", "timer", "jammer", "foil"], || {
    tools.call(["detonator", "timer"]);
    walk("Commander's Quarters");
    cmd("connect timer to detonator");
    tools.call([]);
    // The magnetic boots scramble an id card that is still needed for the armory.
    walk("Junk Yard");
    cmds("get boots; wear boots");
    walk("Warehouse");
    kept = ["Thermos bottle", "headlamp"];
    cmd("drop kit");
    fetch("Thermos bottle", "thermos");
    cmd("empty thermos");
    fetch("space suit", "suit");
    cmds("open hatch; d; close inner door; wear suit; open outer door; d; get explosive; put explosive in thermos; close thermos; u");
    cmds("close outer door; open inner door; take off suit; u; remove boots; drop suit; drop boots");
    walk("Commander's Quarters");
    kept = ["headlamp"];
    cmds("open thermos; get explosive; put explosive in hole; connect detonator to explosive; set timer to 10; w; e; drop thermos");
    fetch("key");
});

task("floyd", ["explosion"], || {
    tools.call(["key", "jammer", "fusor-beam zapgun", "reflective foil"]);
    // The welder may have knocked the jammer away before its frequency was set.
    if peek(83) != 710 { cmd("set jammer to 710"); }
    walk("Dome");
    cmds("unlock bin; open bin; get all; open grating; enter air shaft");
    cmds("d; d; d; d; d; d; d; open grating; turn on jammer; turn off jammer; u");
    cmds("examine floyd; shoot floyd with zapgun; wrap pyramid in foil");
});

solve();
