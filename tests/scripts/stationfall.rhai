// Stationfall

story("55983c43da044e4b49206012c0fe536fbcd9aa1f291f60431d02b836e8cc9094");
win("pc=18042");
lose(|| holds("prompt=9391") && !won());

/// Global 28 is above zero while the player is tired, and 128 while they are hungry.
fn weary() { peek(28) > 0 }
fn hungry() { peek(128) > 0 }

/// The command for the next meal that is within reach, or an empty string.
fn meal() {
    let meals = [
        ["blob of orange goo", "survival kit", "eat orange goo"], ["blob of gray goo", "survival kit", "eat gray goo"],
        ["blue soup", "Thermos bottle", "drink soup"], ["vacuum taffy", "survival kit", "eat taffy"],
        ["cup of nectar", "survival kit", "drink nectar"],
    ].filter(|meal| within(meal[0], meal[1]) && opened(meal[1]));
    if meals.is_empty() { "" } else { meals[0][2] }
}

fn put_down(item, word) { if carry(item) { cmd("drop " + word); } }

fn nap() {
    if !weary() { return; }
    walk("Sick Bay");
    wait_until(|| !weary(), "lie down on bed; wait");
    cmd("stand up");
}

let words = #{
    "survival kit": "kit", "fusor-beam zapgun": "zapgun", "coin": "coin", "stick of ostrich nip": "nip",
    "reflective foil": "foil", "spray can": "can", "detonator": "detonator", "drill": "drill", "jammer": "jammer",
    "medium drill bit": "medium bit", "timer": "timer", "twenty-prong fromitz board": "twenty-prong board", "key": "key",
    "space suit": "suit", "Thermos bottle": "thermos",
};
// Things to pick up again whenever sleep, a fumble or Plato's stun ray knocks them loose.
let kept = [];
let keep = |item| { fetch(item, words[item]); kept.push(item); };
let trail = [room(), room()];
let refuge = "";

on("react", || true, || {
    loop {
        if room() != trail[1] { trail = [trail[1], room()]; }
        let loose = kept.filter(|item| !carry(item) && within(item, room()));
        // Global 72 is zero in the dark, 125 is set while Plato attacks, and 215 once Floyd knows.
        if peek(72) == 0 && carry("headlamp") && !lit("headlamp") {
            cmd("turn on headlamp");
        } else if peek(125) > 0 && here("Plato") {
            cmd(if peek(215) != 0 { "wait" } else { "Floyd, help me" });
        } else if here("hull welder") && peek(13) > 1 {
            // Global 13 counts its turns in a room. It strikes on the fourth and goes when the player does.
            refuge = room();
            walk(trail[0]);
        } else if refuge != "" {
            walk(refuge);
            refuge = "";
        } else if hungry() && carry("survival kit") && opened("survival kit") && meal() != "" {
            cmd(meal());
        } else if !loose.is_empty() {
            cmd(if within("#218", "bed") { "stand up" } else { `get ${words[loose[0]]}` });
        } else {
            break;
        }
    }
});

cmds("E; N; insert robot form in slot; type 3; S; E; open hatch; enter spacetruck");
cmds("close hatch; sit in pilot seat; insert spacecraft form in slot");
// The course chart gives the heading for the time on the chronometer.
let offset = peek(151) / 50 - 132;
cmd(`type ${offset * offset / 4 + 103}`);
wait_until(|| peek(135) >= 6 || within("#66", "#168"));
cmds("stand up; get kit; open kit; open thermos; open hatch; exit");
kept.push("survival kit");

// The form that opens the village, and the rank that opens the armory.
walk("Printing Plant");
cmds("open trash can; get crumpled form");
walk("Laundry");
cmds("open presser; put crumpled form in presser; close presser; turn on presser; open presser; get ironed form");
walk("Commander's Quarters");
cmds("look under bed; get stamp; validate ironed form; drop stamp");
walk("East Connection");
cmd("insert ironed form in slot");
walk("Field Office");
cmds("get headlamp; wear headlamp");
walk("Shady Dan's");
cmds("put id card in machine; turn on machine; type 9; get id card; put id card in pocket");

keep.call("spray can");
nap();
walk("Pet Store");
cmd("open cage");
// The balloon creature drifts to spores in its own or a neighbouring room.
fn lure(place) {
    walk(place);
    while !within("Arcturian balloon creature", place) {
        fetch("spray can", "can");
        walk(place);
        cmd("spray can");
    }
}
for place in ["Broadway", "Makeshift Connector", "East Connection", "Station Control", "South Junction",
              "Level Five", "Level Four", "Level Three"] {
    lure(place);
}
walk("Chapel");
cmds("open pulpit; turn switch");
lure("Chapel");
must("get leash; get star; d; open star; get m hyperdiode", || carry("M-series hyperdiode"));
kept = ["survival kit"];
cmds("drop star; drop can");

walk("Main Storage");
cmds("get detonator; open detonator; get blackened hyperdiode; put m hyperdiode in detonator");
kept.push("detonator");
fetch("detonator");
nap();
while !in_room("Armory") {
    walk("End of Corridor");
    cmds("put id card in reader; N");
}
cmds("drop id card");
keep.call("fusor-beam zapgun");
nap();

// Only Floyd can reach into the heating chamber, and he will not once Plato has turned.
walk("Robot Shop");
while within("medium drill bit", "heating chamber") {
    if here("Floyd") { cmd("Floyd, take medium drill bit"); } else { cmd("wait"); }
    if weary() { nap(); walk("Robot Shop"); }
}
keep.call("medium drill bit");
keep.call("drill");
walk("Commander's Quarters");
cmds("get small bit; drop small bit");
fetch("medium drill bit", "medium bit");
fetch("drill");
cmds("put medium bit in drill; drill hole in safe");
kept = ["survival kit", "fusor-beam zapgun"];
put_down("drill", "drill");
put_down("detonator", "detonator");
nap();

walk("Loan Shark");
cmd("shoot box with zapgun");
keep.call("coin");
walk("Pet Store");
cmds("examine ceiling; open ceiling panel");
keep.call("stick of ostrich nip");
walk("Barbershop");
cmd("break mirror");
keep.call("reflective foil");
nap();
walk("Grocery");
cmd("open bag");
fetch("vacuum taffy", "taffy");
cmd("put taffy in kit");
walk("Greasy Straw");
cmds("look behind counter; get nectar; put nectar in kit");
nap();
walk("Mayor's Office");
cmds("open textbook; read paper; drop paper");
nap();

walk("#148");
// The ostrich follows the nip.
fn lead_ostrich(place) {
    walk(place);
    while !within("ostrich", place) {
        fetch("stick of ostrich nip", "nip");
        walk("ostrich");
        walk(place);
    }
}
for place in ["Trading Post", "Main Street", "South Connection", "South Junction", "East Junction", "North Junction", "The PX"] {
    lead_ostrich(place);
}
cmds("put coin in slot; press 6");
while !within("timer", "The PX") {
    lead_ostrich("The PX");
    if here("ostrich") { cmd("scare ostrich"); }
}
kept = ["survival kit", "fusor-beam zapgun", "reflective foil"];
keep.call("timer");
walk("Commander's Quarters");
fetch("timer");
kept.pop();
cmds("drop timer; connect timer to detonator");
put_down("stick of ostrich nip", "nip");
nap();
walk("Level Five");
kept = ["survival kit"];
put_down("fusor-beam zapgun", "zapgun");
put_down("reflective foil", "foil");

keep.call("twenty-prong fromitz board");
walk("Storage");
fetch("jammer");
// Its battery is short and the station lights fail later.
kept.push("jammer");
cmds("connect twenty-prong board to jammer; set jammer to 710");
kept = ["survival kit"];
walk("Level Five");
cmd("turn off headlamp");
put_down("jammer", "jammer");
nap();

// The lights soon fail, and Plato's attack never ends in the dark, so the headlamp stays on from here.
// Frezone has to stay cold on the way from space to the safe.
walk("Casino");
cmds("turn wheel; u; open locker");
fetch("space suit", "space suit");
walk("Warehouse");
kept.clear();
cmds("get thermos; empty thermos; drop kit");
kept.push("Thermos bottle");
kept.push("space suit");
walk("Junk Yard");
cmds("get boots; wear boots");
walk("Warehouse");
while !carry("space suit") || !carry("Thermos bottle") {
    fetch("space suit", "suit");
    fetch("Thermos bottle", "thermos");
}
walk("Warehouse");
cmds("open hatch; d; close inner door; wear suit; open outer door; d; get explosive; put explosive in thermos; close thermos; u");
kept.pop();
cmds("close outer door; open inner door; take off suit; u; remove boots");
put_down("space suit", "suit");
put_down("pair of magnetic boots", "boots");
walk("Commander's Quarters");
kept.clear();
cmds("open thermos; get explosive; put explosive in hole; connect detonator to explosive; set timer to 10; w; e; drop thermos");
keep.call("key");
nap();
for item in ["jammer", "fusor-beam zapgun", "reflective foil"] { keep.call(item); }
// The welder may have knocked the jammer away before its frequency was set.
if peek(83) != 710 { cmd("set jammer to 710"); }
walk("Dome");
cmds("unlock bin; open bin; get all; open grating; enter air shaft");
cmds("d; d; d; d; d; d; d; open grating; turn on jammer; turn off jammer; u");
cmds("examine floyd; shoot floyd with zapgun; wrap pyramid in foil");
