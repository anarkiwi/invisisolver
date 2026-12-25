// Beyond Zork
//
// The land that can be walked comes first. The mountains and the castle can only be reached on the
// pterodactyl, which answers its whistle three times. Every task starts anywhere, with most things in the
// pack, and leaves what is too bulky where the next task finds it. Monsters and thieves decide what works
// on a turn, so excursions wait in a safe place until a prediction succeeds.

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

/// The parser knows a thing by the last word of its name.
fn noun(name) { name.split(" ").pop() }

fn monsters() {
    ["giant spider", "slug", "eldritch vapor", "guttersnipe", "hellhound", "cruel puppet", "crocodile", "bloodworm",
     "rat-ant", "discipline crab"].filter(|monster| here(monster))
}

/// Ways to spend a turn. A kick at a monster draws other random numbers than waiting does.
fn moves() {
    ["wait", "n", "ne", "e", "se", "s", "sw", "w", "nw", "u", "d"] + monsters().map(|monster| "kick " + noun(monster))
}

/// Whether a condition would hold after a plan. A plan that finds no way out throws.
fn works(plan, condition) {
    try { return would(plan, condition); } catch { return false; }
}

/// Whether a plan leaves the player well for some turns and still with every wand found so far that has a use.
fn safe(plan, turns) {
    let mine = finds().filter(|find| !["bubble gum card", wand("eversion")].contains(find) && owned(find));
    works(plan, || mine.all(|find| owned(find)) && survives(turns))
}

fn passable(place) { safe(|| walk(place), 3) }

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

fn take(object) { must("take " + noun(object), || carry(object)); }

/// Take a thing from the pack or from wherever it is.
fn get(object) {
    if carry(object) { return; }
    if !within(object, "pack") { reach(object); }
    take(object);
}

/// Pass turns until a plan is going to work, then carry it out.
fn lucky(plan, condition) {
    while !works(plan, condition) { cmd("wait"); }
    act(plan);
}

/// Walk through the moor, where the vapor bars every way on some turns.
fn grope(place) {
    for turn in 0..9 {
        if works(|| walk(place), || true) { break; }
        cmd("wait");
    }
    walk(place);
}

/// Wait in a safe place until an excursion among monsters is going to work, then go.
fn raid(plan) {
    while !safe(plan, 1) { cmd("wait"); }
    plan.call();
}

/// Look into the rooms of a floor until the stairs to the next one turn up.
fn explore(table) {
    for room in rooms(table) {
        if !flag(room, 21) { walk(room); }
    }
    cmd("u");
}

/// Climb a floor once its monster is where it lets the whole climb succeed.
fn climb(table, above) {
    while !works(|| explore(table), || in_room(above) && survives(3)) { evade(); }
    explore(table);
}

/// The wands, whose kinds change from game to game, and a card of some value.
fn finds() { ["wand", "staff", "stave", "stick", "rod", "cane", "bubble gum card"] }

fn owned(object) { carry(object) || within(object, "pack") }

/// The first find that meets a condition, or an empty string.
fn first_find(condition) {
    for find in finds() {
        if condition.call(find) { return find; }
    }
    ""
}

/// The rooms of a region that gets its map on the first visit, from the table at an address.
fn rooms(table) {
    let list = [];
    for i in 1..=byte(table) { list.push(`#${byte(table + i)}`); }
    list
}

/// Take what lies in a region entered now.
fn collect(table) {
    for place in rooms(table) {
        for find in finds() {
            if within(find, place) { walk(place); }
        }
    }
    if rooms(table).some(|place| finds().some(|find| within(find, place))) { throw "stolen"; }
}

on("find", || first_find(|find| here(find)) != "", || cmd("take " + noun(first_find(|find| here(find)))));
fn stow() {
    on("pack", || monsters().is_empty() && first_find(|find| carry(find)) != "", || pack([first_find(|find| carry(find))]));
}
stow();

/// Put small things away.
fn pack(words) {
    for word in words { cmd(`put ${noun(word)} in pack`); }
}

/// The name of the wand with a power, or an empty string while the player lacks it.
fn wand(kind) {
    let power = #{ annihilation: -17771, sayonara: -18604, anesthesia: -18472, levitation: -18118, eversion: -18265,
        dispel: -17667 }[kind];
    first_find(|find| find != "bubble gum card" && prop(find, 50) == power && owned(find))
}

/// Take a wand in hand until the next call of stow().
fn draw(kind) {
    let name = wand(kind);
    if name == "" { throw `no ${kind}`; }
    off("pack");
    if !carry(name) { take(name); }
    name
}

/// Do something with a wand in hand once it is going to succeed.
fn wield(kind, commands, condition) {
    let name = draw(kind);
    commands.replace("WAND", name);
    lucky(commands, condition);
    stow();
}

/// Endurance, strength, dexterity, intelligence, compassion and luck are numbered from 0.
fn trait_of(n) { word(peek(166) + 2 * n) }
fn endurance() { trait_of(0) }
fn strength() { trait_of(1) }
fn compassion() { trait_of(4) }

/// The Magick word that belongs to an object, by the text in its property 41.
fn magick(object) {
    let words = [[-9423, "smee"], [-9418, "yabba"], [-9412, "bok"], [-9408, "squirp"], [-9401, "stella"], [-9394, "blarn"],
        [-9388, "prosser"], [-9380, "yquem"], [-9374, "watkin"], [-9367, "jukes"], [-9361, "macuga"]];
    words.find(|word| word[0] == prop(object, 41))[1]
}

/// Pass between the world and the Ethereal Plane. The palimpsest takes the player there and back four times.
fn gate() {
    if !carry("palimpsest") { cmd("take palimpsest"); }
    cmds(`say ${magick("palimpsest")}; put palimpsest in pack`);
}

/// Cross the Ethereal Plane by directions and leave it again.
fn cross(directions) {
    gate();
    for direction in directions { cmd(direction); }
    gate();
}

/// Global 121 is the position of the skyway car: 0 to 3 at the dock, 6, 9 and 12 at the towers. The jungle is laid
/// out on the first visit. The crocodile or the bloodworm bars some ways to the quicksand and back for good, so the
/// first visit has to go there and to the wand as well.
fn jungle(plan) {
    reach("Skyway Entrance");
    wait_until(|| peek(121) == 2);
    cmd("enter gondola");
    wait_until(|| peek(121) == 6);
    cmd("exit gondola");
    raid(|| {
        cmd("d");
        walk("Quicksand");
        collect(0xd949);
        walk("Quicksand");
        plan.call();
        walk("#73");
    });
    while !within("#197", "#285") { cmd(if peek(121) == 6 { "enter gondola" } else { "wait" }); }
    wait_until(|| peek(121) == 0);
    cmd("exit gondola");
}

/// Bring the wand out of a region beyond one of its neighbours. The region is laid out on the first visit, and a
/// monster bars the way out of some dead ends for good, so nobody may cross it before.
fn search(table, border, direction) {
    if visited(table) { return; }
    reach(border);
    raid(|| { cmd(direction); collect(table); walk(border); });
}

fn visited(table) { rooms(table).some(|place| flag(place, 21)) }

fn search_moor() { search(0xd921, "Moor's Edge", "s"); }
fn search_forest() { search(0xd963, "Babbling Brook", "w"); }

fn enter_pub() {
    reach("Outside Pub");
    cmds("open door; w");
}

/// Search the regions that hide a wand until one of some kinds is found. The tower hides one as well. The door of
/// the cellar slams on the way back, so only the palimpsest leads out.
fn seek(kinds) {
    let searches = [search_moor, search_forest,
        || if !visited(0xd949) { jungle(|| ()); },
        || if owned("palimpsest") && !visited(0xd928) { search_cellar(); }];
    for search in searches {
        if kinds.some(|kind| wand(kind) != "") { return; }
        search.call();
    }
}

fn search_cellar() {
    get("lantern");
    enter_pub();
    // The cook opens up after mentioning the wine bottle.
    reach("Kitchen");
    cmd("ask cook about onion");
    wait_until(|| flag("wine bottle", 4));
    cmd("open door");
    // The lantern burns for a few turns only.
    raid(|| { cmds("light lantern; d"); collect(0xd928); cross([]); });
    cmd("drop lantern");
}

/// Go down the tower when the spider leaves the way free, or else cross to the Hilltop.
fn leave_tower() {
    for turn in 0..30 {
        if passable("Hilltop") {
            walk("Hilltop");
            return;
        }
        cmd("wait");
    }
    cross(["s"]);
}

on("salt", || here("slug") && carry("bit of salt"), || cmd("put salt on slug"));
// The market crowd shakes a fish cake loose, which feeds the mind.
on("cake", || here("fish cake"), || cmds("take cake; eat cake"));

// A dorn guards the chest. One of the wands destroys it and another sends it away for a while.
task("lighthouse", [], || {
    seek(["annihilation", "sayonara"]);
    reach("Tidal Flats");
    cmd("take salt");
    reach("Ledge");
    cmd("say lightning");
    reach("Lighthouse");
    climb(0xd92f, "#72");
    climb(0xd934, "#55");
    climb(0xd939, "#124");
    cmd("examine plate");
    let banisher = if wand("annihilation") != "" { "annihilation" } else { "sayonara" };
    wield(banisher, "open chest; point WAND at dorn; open chest", || in_room("#16"));
    wait_until(|| in_room("Lamp Room"));
    cmds("take palimpsest; take outline; read palimpsest");
    pack(["palimpsest", "outline"]);
    leave_tower();
});

task("ring", ["lighthouse"], || {
    enter_pub();
    get("bearskin rug");
    cmd("e");
    reach("Dusty Corner");
    cmds("drop rug; rub feet on rug; touch bunnies; take ring; wear ring");
    leave_tower();
});

// The dorn that was only sent away is back, and lets nobody touch the chest until it is destroyed.
// Trying the door calls the grinder, who does away with the nymph. Without her warning he takes the chest.
task("hurdy-gurdy", ["lighthouse"], || {
    // Flag 39 of the dorn is its life.
    let alive = flag("dorn", 39);
    if alive { seek(["annihilation"]); }
    reach("Lamp Room");
    if alive { wield("annihilation", "close chest; point WAND at dorn", || !here("dorn") && survives(1)); }
    must("close chest; take chest", || carry("sea chest"));
    leave_tower();
    reach("Accardi-by-the-Sea");
    raid(|| {
        walk("Outside Guild Hall");
        cmd("n");
        wait_until(|| !flag("warning nymph", 39));
        cmds("give chest to grinder; take hurdy-gurdy");
        if !carry("hurdy-gurdy") { throw "no hurdy-gurdy"; }
    });
    walk("Lobby");
    bring("hurdy-gurdy", "hurdy-gurdy", "Edge of Storms");
});

// The Implementors dine above the fields. They part with the goblet once the coconut is stolen.
task("goblet", ["lighthouse"], || {
    reach("Hilltop");
    gate();
    cmds("take blade; w; cut outline with blade; w");
    wait_until(|| !in_room("#125"));
    pack(["outline"]);
});

task("whistle", ["lighthouse"], || {
    seek(["anesthesia"]);
    seek(["eversion"]);
    get("limp weed");
    pack(["weed"]);
    reach("Moor's Edge");
    // The vapor steals from the hands, not from the pack, and the latest thing first. It bars the only way out
    // of a dead end until it has stolen something. The wand of eversion will do, and then the arrow.
    let name = draw("anesthesia");
    cmds(`take weed; take ${wand("eversion")}`);
    raid(|| {
        // The pterodactyl lands once the whole moor has been seen.
        for place in rooms(0xd921) {
            if !flag(place, 21) { grope(place); }
        }
        grope("pterodactyl");
        cmds(`point ${name} at pterodactyl; take arrow; put weed on wound; take whistle`);
        grope("Moor's Edge");
        // Flag 13 of the pterodactyl is its wound.
        if !carry("whistle") || flag("pterodactyl", 13) { throw "robbed"; }
    });
    stow();
    pack(["whistle"]);
    cmd("drop arrow");
});

/// Go into the fields, where the goblet keeps the lightning off, do something, and leave the tools at the edge.
fn fields(plan) {
    let tools = ["goblet", "hurdy-gurdy", "key"];
    reach("Edge of Storms");
    for tool in tools { cmd("take " + tool); }
    cmd("w");
    for field in rooms(0xd93e) {
        if !flag(field, 21) { walk(field); }
    }
    plan.call();
    walk("Edge of Storms");
    for tool in tools { cmd("drop " + tool); }
}

// The compass rose steers the wind. Color shows which key the corbies fear, and the farm house brings it.
task("rose", ["goblet", "hurdy-gurdy"], || fields(|| {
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
    take("rose");
    pack(["rose"]);
}));

// Charms against the lucksuckers of the caverns.
task("clover", ["goblet"], || fields(|| {
    walk("four-leaf clover");
    take("four-leaf clover");
    pack(["clover"]);
}));

task("horseshoe", [], || {
    search_moor();
    get("old horseshoe");
    pack(["horseshoe"]);
});

task("market", ["lighthouse"], || {
    search_forest();
    reach("South Market");
    cmd("n");
    walk("North Market");
    cmds("open door; w; take card; buy rabbit's foot with card");
    take("rabbit's foot");
    pack(["foot"]);
    cmds("open door; e");
});

task("caterpillar", ["goblet", "hurdy-gurdy"], || fields(|| {
    // It may have left the fields for a while.
    wait_until(|| works(|| walk("butterfly"), || true));
    walk("butterfly");
    // It perches on the goblet, which ages it in the hurdy-gurdy.
    lucky("open hurdy-gurdy; put goblet in hurdy-gurdy; close hurdy-gurdy; turn dial to clock; turn crank left; "
        + "open hurdy-gurdy; take caterpillar", || carry("#388"));
    cmd("take goblet");
}));

// Every use of the levitation wand takes most of the strength. The animals thank with compassion.
task("saddle", ["lighthouse"], || {
    seek(["levitation"]);
    reach("Stablehouse");
    let before = compassion();
    wait_until(|| strength() > 5);
    wield("levitation", "point WAND at unicorn", || compassion() > before);
    wait_until(|| strength() > 5);
    wield("levitation", "point WAND at saddle", || here("saddle"));
    get("saddle");
    bring("saddle", "saddle", "Mizniaport");
});

task("hungus", ["lighthouse"], || {
    seek(["levitation"]);
    let before = compassion();
    jungle(|| {
        cmds(`point ${draw("levitation")} at baby hungus`);
        if compassion() == before { throw "no thanks"; }
        stow();
    });
});

solve();

reach("Mizniaport");
cmd("take saddle");

/// Call the pterodactyl and fly round to a region. Global 171 is the region below. The rose turns the wind to
/// the back of the pterodactyl.
fn fly(region) {
    let legs = #{ "14": ["nw", "se"], "10": ["ne", "sw"], "7": ["se", "nw"], "13": ["w", "e"], "12": ["sw", "ne"] };
    cmds("take whistle; blow whistle; put whistle in pack; take rose");
    if carry("saddle") { cmd("put saddle on pterodactyl"); }
    cmds("mount pterodactyl; u");
    while peek(171) != region {
        let below = peek(171);
        let leg = legs[`${below}`];
        cmd("turn rose to " + leg[1]);
        must(leg[0], || peek(171) != below);
    }
    cmds("d; dismount pterodactyl; put rose in pack");
}

/// Go to the mountains. Property 29 of a room is its region.
fn mountains() {
    if prop(room(), 29) != 14 { fly(14); }
}

task("sphere", [], || {
    mountains();
    reach("Thriff");
    cmds("s; w; w; open mailbox; take leaflet; read leaflet; open parcel; put burin in pack; open door; s");
    cmds("search chemicals; take black hemisphere; put black hemisphere in pack; read diary");
    // The snowdrift on the trail to the peak is a wight. Banish it or burn it from the safety of the laboratory.
    raid(|| {
        let name = draw(if wand("sayonara") != "" { "sayonara" } else { "annihilation" });
        cmds(`n; w; point ${name} at wight`);
        if here("snow wight") { throw "still there"; }
        cmd("s");
        stow();
    });
    wait_until(|| strength() > 5);
    // The dome bursts into a lava flow that reaches the village in global 4 turns. While it glows, only the ring
    // keeps the heat off and a glyph can still be written.
    let name = draw("dispel");
    cmds(`take burin; n; w; point ${name} at dome; e; e; n`);
    wait_until(|| peek(4) == 0);
    cmds("s; inscribe glyph with burin");
    stow();
    wait_until(|| here("Cardinal Toolbox"));
    cmd("ask toolbox for reliquary");
    cmds("drop burin; open reliquary; take white hemisphere; drop reliquary; take black hemisphere; put peg in hole");
    must("put sphere in pack", || within("#340", "pack"));
});

// Hunters follow the tracks of the minx, and hiding it from them takes compassion.
task("minx", [], || {
    mountains();
    reach("Mountain Pasture");
    wait_until(|| here("footprints"));
    cmd("erase footprints");
    wait_until(|| here("minx"));
});

task("jar", [], || {
    fly(10);
    // Global 37 counts the turns of the royal scene.
    cmds("hide behind bush; take root; eat root");
    wait_until(|| peek(37) == 0 && holder("crystal jar") != "");
    cmds("exit bush; open statue");
    take("crystal jar");
});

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

// The caverns are laid out on entering them, and the lucksuckers burst mirrors. The shadow stands in the
// southeast corner, so the last turn of the beam is the same for every way in.
// Global 165 is the scene in the gray sphere, whose warlock speaks the word that opens the walls. The shadow
// takes most of the compassion.
task("coconut", ["sphere", "minx", "jar"], || {
    mountains();
    cmd("take sphere");
    wait_until(|| peek(165) == 1, "look in sphere");
    reach("Rock Wall");
    cmds("drop sphere; drop caterpillar; open jar; take clover; take horseshoe; take foot");
    take("circlet");
    cmds(`say "${magick("#433")}"; open door`);
    lucky(|| {
        careful("in");
        let route = beam();
        if route == () || bends(route) > 5 { throw "too few mirrors"; }
        let way = 7;
        for turn in route.turns {
            if turn != 0 { reflect(way, turn); }
            way = (way + turn) % 8;
            careful(["n", "ne", "e", "se", "s", "sw", "w", "nw"][way]);
            // Global 62 is the light.
            if peek(62) == 0 { throw "no beam"; }
        }
        reflect(way, 6);
        if holder("shadow") != "" { throw "the shadow remains"; }
        cmds("search plunder; take coconut; wait; wait; wait; wait");
    }, || asks_key());
    key("space");
});

solve();
