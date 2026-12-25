// Beyond Zork

// The story comes to this address after the earthquake, and only with the coconut in hand.
win("pc=3ce61");
player("#197");
lose(|| ended() || in_room("Death"));

cmds("no; begin");
keys("space space down down down enter");
// Endurance, strength, dexterity, intelligence, compassion and luck.
for points in [7, 5, 0, 48, 0, 0] {
    for point in 0..points { key("right"); }
    key("down");
}
key("enter");
cmds("yes; male; frank; yes; yes; no");
key("space");

fn monsters() {
    [["giant spider", "spider"], ["slug", "slug"], ["eldritch vapor", "vapor"], ["guttersnipe", "guttersnipe"],
     ["hellhound", "hellhound"], ["cruel puppet", "puppet"], ["crocodile", "crocodile"], ["bloodworm", "bloodworm"],
     ["rat-ant", "rat-ant"], ["discipline crab", "crab"]].filter(|monster| here(monster[0]))
}

/// Ways to spend a turn. A kick at a monster draws other random numbers than waiting does.
fn moves() {
    ["wait", "n", "ne", "e", "se", "s", "sw", "w", "nw", "u", "d"] + monsters().map(|monster| "kick " + monster[1])
}

/// Whether a condition would hold after a plan. A plan that finds no way out throws.
fn works(plan, condition) {
    try { return would(plan, condition); } catch { return false; }
}

fn passable(place) { works(|| walk(place), || survives(3)) }

/// Take a turn after which a condition holds. Global 124 counts turns, and a refused move takes none.
fn turn(condition) {
    let now = peek(124);
    choose(moves(), || peek(124) > now && condition.call())
}

/// Whether some moves keep the player alive for a number of turns.
fn survives(turns) {
    let now = peek(124);
    turns == 0 || moves().some(|step| would(step, || peek(124) > now && survives(turns - 1)))
}

fn endurance() { word(peek(166)) }

/// The most endurance some moves leave after a number of turns.
fn outlook(turns) {
    if turns == 0 { return endurance(); }
    let now = peek(124);
    let best = 0;
    for step in moves() {
        let left = predict(|| { cmd(step); if peek(124) > now { outlook(turns - 1) } else { 0 } });
        if left != () && left > best { best = left; }
    }
    best
}

/// Take the turn with the best outlook.
fn evade() {
    let best = outlook(3);
    if best == 0 || !turn(|| outlook(2) == best) { throw "cornered"; }
}

/// Walk to a room or an object. A monster on the way can kill, so step aside until there is a safe way.
fn reach(place) {
    while !passable(place) {
        if !turn(|| passable(place)) { evade(); }
    }
    walk(place);
}

fn get(object, word) {
    reach(object);
    must("take " + word, || carry(object));
}

/// Walk through the moor, where the vapor bars every way on some turns.
fn grope(place) {
    for turn in 0..9 {
        if works(|| walk(place), || true) { break; }
        cmd("wait");
    }
    walk(place);
}

fn owned(id) { carry(id) || within(id, "pack") }

/// Whether nothing found so far was stolen or left behind. One wand is sold for a charm.
fn complete() {
    finds().all(|find| find[1] == "card" || holder(find[0]) == "" || holder(find[0]) == "display case" || owned(find[0]))
}

/// Carry out a plan among monsters from a safe place, waiting there until it is going to work.
fn raid(plan) {
    for turn in 0..100 {
        if works(plan, || complete() && survives(1)) {
            plan.call();
            return;
        }
        cmd("wait");
    }
    plan.call();
    throw `the raid never works: ${finds().map(|find| [find[1], holder(find[0])])}`;
}

/// Look into the rooms of a floor until the stairs to the next one turn up.
fn explore(rooms) {
    for room in rooms {
        if !flag(room, 21) { walk(room); }
    }
    cmd("u");
}

/// Climb a floor once its monster is where it lets the whole climb succeed.
fn climb(rooms, above) {
    while !works(|| explore(rooms), || in_room(above) && survives(3)) { evade(); }
    explore(rooms);
}

/// Things whose kind changes from game to game. Property 50 of a wand is the routine that gives its power.
fn finds() {
    [["#157", "wand"], ["#432", "staff"], ["#346", "stave"], ["#146", "stick"], ["#419", "rod"], ["#203", "cane"],
     ["#220", "card"]]
}

fn power(kind) {
    switch kind {
        "annihilation" => -17771,
        "sayonara" => -18604,
        "anesthesia" => -18472,
        "eversion" => -18265,
        "levitation" => -18118,
        "dispel" => -17667,
    }
}

fn first_find(condition) {
    for find in finds() {
        if condition.call(find[0]) { return find[1]; }
    }
    ""
}

on("find", || first_find(|id| here(id)) != "", || cmd("take " + first_find(|id| here(id))));
fn stow() {
    on("pack", || monsters().is_empty() && first_find(|id| carry(id)) != "", || cmd(`put ${first_find(|id| carry(id))} in pack`));
}

/// Put everything away that is not in use.
fn tidy() {
    for item in ["palimpsest", "phase blade", "whistle", "lantern", "arrow"] {
        if carry(item) { cmd(`put ${item} in pack`); }
    }
    for find in finds() {
        if carry(find[0]) { cmd(`put ${find[1]} in pack`); }
    }
}

stow();
on("salt", || here("slug") && carry("bit of salt"), || cmd("put salt on slug"));

cmds("nw; take limp weed; put weed in pack; se; e; s; take lantern; open door; w; take rug; e; e");

/// Take every find that lies in the regions entered so far. Making the map of a region puts its finds in place.
fn collect() {
    for find in finds() {
        if holder(find[0]) != "" && !owned(find[0]) { walk(find[0]); }
    }
}

// Global 121 is the position of the skyway car: 0 to 3 at the dock, 6, 9 and 12 at the towers.
fn to_jungle() {
    reach("Skyway Entrance");
    wait_until(|| peek(121) == 2);
    cmd("enter gondola");
    wait_until(|| peek(121) == 6);
    cmd("exit gondola");
}

fn from_jungle() {
    reach("#73");
    while !within("#197", "#285") {
        if peek(121) == 6 { cmd("enter gondola"); } else { cmd("wait"); }
    }
    wait_until(|| peek(121) == 0);
    cmd("exit gondola");
}

reach("Moor's Edge");
raid(|| { cmd("s"); collect(); walk("Moor's Edge"); });
reach("Babbling Brook");
raid(|| { cmd("w"); collect(); walk("Babbling Brook"); });
to_jungle();
raid(|| { cmd("d"); walk("#47"); collect(); walk("#73"); });
from_jungle();

/// The name of the wand with a power, or an empty string while it is still in the cellar.
fn wand(kind) {
    for find in finds() {
        if prop(find[0], 50) == power(kind) && owned(find[0]) { return find[1]; }
    }
    ""
}

/// Take a wand in hand until the next call of stow().
fn draw(kind) {
    let name = wand(kind);
    off("pack");
    if !carry(finds().find(|find| find[1] == name)[0]) { cmd("take " + name); }
    name
}

/// Do something with a wand in hand once it is going to succeed.
fn wield(kind, commands, condition) {
    let name = draw(kind);
    commands.replace("WAND", name);
    while !works(commands, condition) { cmd("wait"); }
    cmds(commands);
    stow();
}

fn strength() { word(peek(166) + 2) }

reach("Tidal Flats");
cmd("take salt");
reach("Ledge");
cmd("say lightning");
reach("Lighthouse");
climb(["#94", "#27", "#98", "#19"], "#72");
climb(["#14", "#76", "#7"], "#55");
climb(["#4", "#58", "#117"], "#124");
let banisher = if wand("annihilation") != "" { "annihilation" } else { "sayonara" };
cmd("examine plate");
wield(banisher, "open chest; point WAND at dorn; open chest", || in_room("#16"));
wait_until(|| in_room("Lamp Room"));
cmds("take palimpsest; take outline; put outline in pack; read palimpsest; put palimpsest in pack");
raid(|| {
    reach("Dusty Corner");
    cmds("drop rug; rub feet on rug; touch bunnies; take ring; wear ring");
    reach("Lamp Room");
});

/// The Magick word that belongs to an object, by the text in its property 41.
fn magick(object) {
    switch prop(object, 41) {
        -9423 => "smee",
        -9418 => "yabba",
        -9412 => "bok",
        -9408 => "squirp",
        -9401 => "stella",
        -9394 => "blarn",
        -9388 => "prosser",
        -9380 => "yquem",
        -9374 => "watkin",
        -9367 => "jukes",
        -9361 => "macuga",
        _ => throw `no word on ${object}`
    }
}

/// Pass between the world and the Ethereal Plane.
fn gate() {
    if !carry("palimpsest") { cmd("take palimpsest"); }
    cmd("say " + magick("palimpsest"));
}

/// Cross the Ethereal Plane by directions and leave it again.
fn cross(directions) {
    gate();
    for direction in directions { cmd(direction); }
    gate();
}

/// Fetch the wand from the cellar under the pub. The door slams on the way back, so leave by the Ethereal Plane.
fn cellar(directions) {
    reach("Kitchen");
    // The cook opens up after mentioning the wine bottle.
    cmd("ask cook about onion");
    wait_until(|| flag("wine bottle", 4));
    if !carry("lantern") { cmd("take lantern"); }
    cmds("open door; light lantern");
    raid(|| { cmd("d"); collect(); cross(directions); });
}

// The dorn lets nobody touch the chest while it is about, and only annihilation keeps it away.
if banisher == "sayonara" {
    cross(["s"]);
    cellar(["n"]);
    reach("Lamp Room");
    wield("annihilation", "close chest; point WAND at dorn", || !here("dorn") && survives(1));
}
cmds("close chest; take chest");
gate();
cmds("take blade; sw; cut outline with blade; sw");
wait_until(|| !in_room("#125"));
tidy();

reach("Accardi-by-the-Sea");
// Trying the door calls the grinder, who does away with the nymph. Without her warning he takes the chest.
raid(|| {
    walk("Outside Guild Hall");
    cmd("n");
    wait_until(|| !flag("warning nymph", 39));
    cmds("give chest to grinder; take hurdy-gurdy");
    if !carry("hurdy-gurdy") { throw "no hurdy-gurdy"; }
});
walk("Lobby");

for kind in ["anesthesia", "levitation"] {
    if wand(kind) == "" { cellar([]); }
}

let moor = ["Gasses", "Eyes", "Deep Mist", "Noises", "Mud Flats", "Odors"];
reach("Moor's Edge");
// The vapor steals from the hands, not from the pack. It bars the only way out of a dead end until it has stolen
// something, so carry things that are of no more use.
cmd("drop hurdy-gurdy");
for bait in ["palimpsest", "lantern"] {
    if !carry(bait) { cmd("take " + bait); }
}
// Seeing the whole moor brings the pterodactyl.
raid(|| {
    for place in moor {
        if !flag(place, 21) { grope(place); }
    }
    grope("Moor's Edge");
});
let name = draw("anesthesia");
cmd("take weed");
raid(|| {
    grope("pterodactyl");
    cmds(`point ${name} at pterodactyl; take arrow; put weed on wound; take whistle`);
    grope("Moor's Edge");
    // Flag 13 of the pterodactyl is its wound.
    if !carry("whistle") || flag("pterodactyl", 13) { throw "robbed"; }
});
stow();
tidy();
cmd("take hurdy-gurdy");

reach("Edge of Storms");
cmd("take goblet");
cmd("w");

// The compass rose steers the wind. Color shows which key the corbies fear, and the farm house brings it.
for field in ["#10", "#63", "#84", "#104", "#110", "#123"] {
    if !flag(field, 21) { walk(field); }
}
walk("#394");
cmds("close hurdy-gurdy; turn dial to eye; turn crank right; examine scarecrow");
wait_until(|| !flag("#387", 29));
// Global 7 is the field where the house came down.
walk(`#${peek(7)}`);
cmd("in");
wait_until(|| holder("#197") == "Farm House" && peek(10) == 0);
cmds("open door; out; examine flowers");
wait_until(|| flag("jewel box", 45));
// Global 24 is the key with the color of that scarecrow.
let color = #{ "#133": "mauve", "#165": "puce", "#431": "lavender" }[`#${peek(24)}`];
must(`take ${color} key`, || carry(`#${peek(24)}`));
walk("#81");
must("take rose", || carry("#280"));
cmd("put rose in pack");

// Charms against the lucksuckers of the caverns.
walk("four-leaf clover");
must("take clover", || carry("four-leaf clover"));
cmd("put clover in pack");
walk("butterfly");
wait_until(|| within("butterfly", "goblet"));
cmds("open hurdy-gurdy; put goblet in hurdy-gurdy; close hurdy-gurdy; turn dial to clock; turn crank left; open hurdy-gurdy");
must("take caterpillar", || carry("#388"));
cmds("drop hurdy-gurdy; drop key");

// Every use of the levitation wand takes most of the strength. The unicorn thanks with compassion.
fn levitate(target, condition) { wield("levitation", `point WAND at ${target}`, condition); }

fn compassion() { word(peek(166) + 8) }

// Leaving the busy market shakes a fish cake loose, which feeds the mind.
fn wits() { word(peek(166) + 6) }

reach("South Market");
cmd("n");
must("take cake", || carry("fish cake"));
cmd("eat cake");
// The spent wand pays for the third charm.
cmds("n; open door; w");
let name = draw("anesthesia");
cmd(`buy rabbit's foot with ${name}`);
must("take foot", || carry("rabbit's foot"));
cmd("put foot in pack");
stow();
cmds("open door; e");

reach("Stablehouse");
tidy();
let before = compassion();
levitate("unicorn", || compassion() > before);
wait_until(|| strength() > 5);
levitate("saddle", || here("saddle"));
tidy();
get("saddle", "saddle");
must("take horseshoe", || carry("old horseshoe"));
cmd("put horseshoe in pack");

to_jungle();
raid(|| {
    cmd("d");
    walk("Quicksand");
    let thanks = compassion();
    let name = draw("levitation");
    cmds(`point ${name} at baby hungus`);
    if compassion() == thanks { throw "no thanks"; }
    walk("#73");
    stow();
});
from_jungle();
reach("Mizniaport");

// Global 171 is the region below while flying.
fn fly(legs) {
    cmds("take whistle; blow whistle; put whistle in pack; take rose");
    if carry("saddle") { cmd("put saddle on pterodactyl"); }
    cmds("mount pterodactyl; u");
    glide(legs);
}

fn glide(legs) {
    // The rose turns the wind to the back of the pterodactyl.
    let back = #{ n: "s", ne: "sw", e: "w", se: "nw", s: "n", sw: "ne", w: "e", nw: "se" };
    for leg in legs {
        cmd(`turn rose to ${back[leg[0]]}`);
        must(leg[0], || peek(171) == leg[1]);
    }
    cmds("d; dismount pterodactyl; put rose in pack");
}

fly([["w", 12], ["sw", 14]]);
cmds("s; w; w; open mailbox; take leaflet; read leaflet; open parcel; put burin in pack; open door; s");
cmds("search chemicals; take black hemisphere; put black hemisphere in pack; read diary");

// The snowdrift on the trail to the peak is a wight. Banish it or burn it from the safety of the laboratory.
fn blast(monster, target) {
    let name = draw(if wand("sayonara") != "" { "sayonara" } else { "annihilation" });
    cmds(`n; w; point ${name} at ${target}`);
    if here(monster) { throw "still there"; }
    cmd("s");
    stow();
}
raid(|| blast("snow wight", "wight"));
wait_until(|| strength() > 5);

// The dome bursts into a lava flow that reaches the village in global 4 turns. Global 146 is the time it glows,
// when only the ring keeps the heat off and a glyph can still be written.
let name = draw("dispel");
cmds(`take burin; n; w; point ${name} at dome; e; e; n`);
wait_until(|| peek(4) == 0);
cmds("s; inscribe glyph with burin");
stow();
wait_until(|| here("Cardinal Toolbox"));
cmd("ask toolbox for reliquary");
cmds("drop burin; open reliquary; take white hemisphere; drop reliquary; take black hemisphere; put peg in hole");

// Hunters follow the tracks of the minx, and hiding it from them takes compassion.
reach("Mountain Pasture");
wait_until(|| here("footprints"));
cmd("erase footprints");
wait_until(|| here("minx"));

fly([["nw", 10]]);
// Global 37 counts the turns of the royal scene.
cmds("hide behind bush; take root; eat root");
wait_until(|| peek(37) == 0 && holder("crystal jar") != "");
cmds("exit bush; open statue");
must("take jar", || carry("crystal jar"));

// Global 165 is the scene in the gray sphere, whose warlock speaks the word that opens the walls.
wait_until(|| wits() > 68);
while peek(165) != 1 { cmd("look in sphere"); }

fly([["ne", 7], ["se", 13], ["w", 12], ["sw", 14]]);
reach("Rock Wall");
tidy();
cmds("drop sphere; drop caterpillar; open jar; take clover; take horseshoe; take foot");
must("take circlet", || carry("circlet"));
cmds(`say "${magick("#433")}"; open door`);

/// The address of an exit, or 0 when the room has none that way.
fn way_out(room, direction) {
    try { return prop(`#${room}`, direction); } catch { return 0; }
}

/// The straightest way for a sunbeam from the open wall to the treasure. Rooms join at their corners only,
/// property 63 - way is the exit in a direction, and a turn is counted in eighths of a circle.
fn beam() {
    let routes = [#{ room: 103, way: 7, turns: [] }];
    let best = ();
    while routes.len() > 0 {
        let route = routes.remove(0);
        if route.room == 127 {
            if best == () || bends(route) < bends(best) { best = route; }
            continue;
        }
        if route.turns.len() > 8 { continue; }
        for turn in [0, 2, 6] {
            let way = (route.way + turn) % 8;
            let exit = way_out(route.room, 63 - way);
            if exit == 0 { continue; }
            let kind = word(exit) / 256;
            if kind == 2 || kind == 3 {
                routes.push(#{ room: word(exit + 2), way: way, turns: route.turns + [turn] });
            }
        }
    }
    best
}

fn bends(route) { route.turns.filter(|turn| turn != 0).len() }

/// Take a turn in the caverns, and spend a charm on a lucksucker that turns up.
fn careful(command) {
    cmd(command);
    for charm in ["four-leaf clover", "old horseshoe", "rabbit's foot"] {
        for lucksucker in ["#399", "#290", "#325"] {
            if carry(charm) && here(lucksucker) { cmd(`hit lucksucker with ${charm.split(" ")[1]}`); }
        }
    }
}

/// Blow a mirror that turns a beam by a quarter circle.
fn reflect(way, turn) {
    let names = ["north", "northeast", "east", "southeast", "south", "southwest", "west", "northwest"];
    let facing = if turn == 2 { way + 3 } else { way + 5 };
    careful("blow bubble");
    careful(`turn mirror to ${names[facing % 8]}`);
}

let ways = ["n", "ne", "e", "se", "s", "sw", "w", "nw"];
// The caverns are laid out on entering them, and the lucksuckers burst mirrors. The shadow stands in the
// southeast corner, so the last turn of the beam is the same for every way in.
let last = || {
    careful("in");
    let route = beam();
    if route == () || bends(route) > 5 { throw "too few mirrors"; }
    let way = 7;
    for turn in route.turns {
        if turn != 0 { reflect(way, turn); }
        way = (way + turn) % 8;
        careful(ways[way]);
        // Global 62 is the light.
        if peek(62) == 0 { throw "no beam"; }
    }
    reflect(way, 6);
    if holder("shadow") != "" { throw "the shadow remains"; }
    cmds("search plunder; take coconut; wait; wait; wait; wait");
};
while !works(last, || asks_key()) { cmd("wait"); }
last.call();
key("space");
