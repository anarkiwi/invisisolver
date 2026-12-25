// stationfall
story("55983c43da044e4b49206012c0fe536fbcd9aa1f291f60431d02b836e8cc9094");
win("pc=18042");
lose(|| holds("prompt=9391") && !holds("pc=18042"));
watch("pc=18042");

fn weary() { peek(28) > 0 }
fn dark() { peek(72) == 0 }
fn hungry() { peek(128) > 0 }
fn welder_stage() { peek(13) }
fn plato_attacks() { peek(125) > 0 && here("Plato") }
fn floyd_alerted() { peek(215) != 0 }

fn eat() {
    if within("blob of orange goo", "survival kit") { cmd("eat orange goo"); }
    else if within("blob of gray goo", "survival kit") { cmd("eat gray goo"); }
    else if within("blue soup", "Thermos bottle") && opened("Thermos bottle") { cmd("drink soup"); }
    else if within("vacuum taffy", "survival kit") { cmd("eat taffy"); }
    else if within("cup of nectar", "survival kit") { cmd("drink nectar"); }
    else { return false; }
    true
}

fn put_down(item, word) { if carry(item) { cmd("drop " + word); } }

fn nap() {
    if !weary() { return; }
    walk("Sick Bay");
    while weary() { cmds("lie down on bed; wait"); }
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
let trail = [room(), room()];
let refuge = "";

on("react", || true, || {
    loop {
        if room() != trail[1] { trail = [trail[1], room()]; }
        let loose = kept.filter(|item| !carry(item) && within(item, room()));
        if dark() && carry("headlamp") && !lit("headlamp") {
            cmd("turn on headlamp");
        } else if plato_attacks() {
            cmd(if floyd_alerted() { "wait" } else { "Floyd, help me" });
        } else if here("hull welder") && welder_stage() > 1 {
            // It strikes on its fourth turn in a room and goes when the player does.
            refuge = room();
            walk(trail[0]);
        } else if refuge != "" {
            walk(refuge);
            refuge = "";
        } else if hungry() && carry("survival kit") && opened("survival kit") && eat() {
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

fetch("spray can", "can");
kept.push("spray can");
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
cmds("get leash; get star; D; open star; get m hyperdiode");
if !carry("M-series hyperdiode") { throw "no hyperdiode"; }
kept.clear();
kept.push("survival kit");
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
fetch("fusor-beam zapgun", "zapgun");
kept.push("fusor-beam zapgun");
nap();

// Only Floyd can reach into the heating chamber, and he will not once Plato has turned.
walk("Robot Shop");
while within("medium drill bit", "heating chamber") {
    if here("Floyd") { cmd("Floyd, take medium drill bit"); } else { cmd("wait"); }
    if weary() { nap(); walk("Robot Shop"); }
}
fetch("medium drill bit", "medium bit");
kept.push("medium drill bit");
fetch("drill");
kept.push("drill");
walk("Commander's Quarters");
cmds("get small bit; drop small bit");
fetch("medium drill bit", "medium bit");
fetch("drill");
cmds("put medium bit in drill; drill hole in safe");
kept.clear();
kept.push("survival kit");
kept.push("fusor-beam zapgun");
put_down("drill", "drill");
put_down("detonator", "detonator");
nap();

walk("Loan Shark");
cmd("shoot box with zapgun");
fetch("coin");
kept.push("coin");
walk("Pet Store");
cmds("examine ceiling; open ceiling panel");
fetch("stick of ostrich nip", "nip");
kept.push("stick of ostrich nip");
walk("Barbershop");
cmd("break mirror");
fetch("reflective foil", "foil");
kept.push("reflective foil");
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
kept.clear();
kept.push("survival kit");
kept.push("fusor-beam zapgun");
kept.push("reflective foil");
fetch("timer");
kept.push("timer");
walk("Commander's Quarters");
fetch("timer");
kept.pop();
cmds("drop timer; connect timer to detonator");
put_down("stick of ostrich nip", "nip");
nap();
walk("Level Five");
kept.clear();
kept.push("survival kit");
put_down("fusor-beam zapgun", "zapgun");
put_down("reflective foil", "foil");

fetch("twenty-prong fromitz board", "twenty-prong board");
kept.push("twenty-prong fromitz board");
walk("Storage");
fetch("jammer");
// Its battery is short and the station lights fail later.
kept.push("jammer");
cmds("connect twenty-prong board to jammer; set jammer to 710");
kept.clear();
kept.push("survival kit");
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
fetch("key");
kept.push("key");
nap();
for item in ["jammer", "fusor-beam zapgun", "reflective foil"] {
    fetch(item, words[item]);
    kept.push(item);
}
// The welder may have knocked the jammer away before its frequency was set.
if peek(83) != 710 { cmd("set jammer to 710"); }
walk("Dome");
cmds("unlock bin; open bin; get all; open grating; enter air shaft");
cmds("d; d; d; d; d; d; d; open grating; turn on jammer; turn off jammer; u");
cmds("examine floyd; shoot floyd with zapgun; wrap pyramid in foil");
