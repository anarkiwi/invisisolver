// Mini-Zork II
//
// Release 2 cannot be won. The balloon's fire needs an open receptacle, but the bag's handler (b8d1)
// also answers for the receptacle and refuses to open it. The crown, stamp and zorkmid lie beyond
// the balloon, and without them the demon's fee of ten treasures cannot be paid. The goal is as far
// as it goes: every other treasure paid, and the refusal.
//
// Once the demon stands in his pentagram the Wizard casts no more spells, so most treasures
// come after him. Earlier stages that a spell would ruin start only when none will come.

story("29fb04d8c2cc76ff43a137258c691a59b6e9c01cf593e5f0818d24222c79eeae");
// Global 134 counts the treasures paid.
win("global:134=7");
win("pc=b917");
// Global 92 counts deaths, and each costs ten points.
lose(|| peek(92) > 0);

/// Leaving the Carousel Room while it spins mostly crashes the game, which stores the exits it has
/// used in static memory (34eb). Walk once that will not happen on the way. The Topiary is deadly.
fn walk(place) {
    let way = || { light_lamp(); walk(place, ["Topiary"]); true };
    for turn in 0..100 {
        if predict(way) == true { break; }
        idle();
    }
    way.call();
}

/// Global 83 numbers the Wizard's spell while it lasts.
fn spellbound() { peek(83) > 0 }

fn light_lamp() {
    if !carry("lamp") && here("lamp") { cmd("get lamp"); }
    if carry("lamp") && !lit("lamp") { cmd("turn on lamp"); }
}

/// The lamp burns out, so save it while nothing else happens. It must burn when the Wizard
/// makes the player drop it or flee.
fn idle() {
    let burning = carry("lamp") && lit("lamp");
    let ways = if burning { ["turn off lamp", "wait"] } else { ["wait", "turn on lamp"] };
    if !choose(ways, || carry("lamp") && peek(92) == 0) { cmd("wait"); }
}

fn outlast_spell() {
    while spellbound() { idle(); }
    light_lamp();
}

/// Take a stage from a room, carrying some items, once it will reach its goal without a spell or a
/// death. Until then a spell may move the player or their belongings.
fn undisturbed(items, room, stage, done) {
    let run = || { light_lamp(); stage.call(); };
    let trial = || {
        lose(|| spellbound() || peek(92) > 0);
        run.call();
        done.call()
    };
    for turn in 0..300 {
        while !(in_room(room) && items.all(|item| carry(item[0]))) {
            light_lamp();
            for item in items { fetch(item[0], item[1]); }
            walk(room);
        }
        if predict(trial) == true { run.call(); return; }
        idle();
    }
    throw "the stage never succeeds";
}

/// Water weighs the bucket down or lets it rise.
fn ride(to, command) {
    while !in_room(to) {
        cmd(if within("#29", "wooden bucket") { command } else { "get in bucket" });
    }
    cmd("get out of bucket");
}

/// The dragon follows whoever annoys it, and drowns when it meets the ice.
fn lure_dragon() {
    while holder("huge red dragon") != "" {
        if here("huge red dragon") {
            cmd("hit dragon with sword");
            cmd(if in_room("Cool Room") { "w" } else { "s" });
        } else {
            walk("huge red dragon");
        }
    }
}

/// The princess leaves at once when the chest wakes her. The unicorn gives its key to her escort.
fn escort_princess() {
    walk("Dragon's Lair");
    while within("beautiful princess", "Dragon's Lair") { cmd("open chest"); }
    while !carry("delicate gold key") {
        if here("delicate gold key") { cmd("get gold key"); }
        else if within("beautiful princess", room()) { cmd("wait"); }
        else { walk("beautiful princess"); }
    }
}

/// Global 87 is set once the demon has his fee of ten treasures.
fn pay(treasures) {
    for item in treasures { fetch(item[0], item[1]); }
    walk("Pentagram Room");
    for item in treasures { cmd(`give ${item[1]} to demon`); }
}

cmds("get lamp; light lamp");
// The topiary animals close in on whoever a spell keeps there.
avoid(|| peek(92) > 0 || spellbound() && in_room("Topiary"), ["wait", "look"]);
on("spell", || spellbound(), || outlast_spell());
let teapot = ["china teapot", "teapot"];
let blue = ["blue crystal sphere", "blue sphere"];
let red = ["red crystal sphere", "red sphere"];
let key = ["delicate gold key", "gold key"];
let candy = ["package of candy", "candy"];
let portrait = ["portrait of J. Pierpont Flathead", "portrait"];
let sword = ["elvish sword", "sword"];

undisturbed([sword], "Stone Bridge", || lure_dragon(), || true);
cmd("drop sword");

undisturbed([teapot, ["place mat", "mat"], ["letter opener", "opener"]], "Ledge in Ravine", || {
    cmds("put mat under door; put opener in keyhole; remove opener; drop opener; pull mat; get rusty key");
    cmds("unlock door with rusty key; open door; drop rusty key; n; get blue sphere");
}, || carry("blue crystal sphere"));
undisturbed([], "Dragon Room", || escort_princess(), || true);

// The well, the cakes and the robot. Floating or falling at the Top of Well is fatal.
at("Riddle Room", ["answer \"a well\""]);
undisturbed([teapot, blue, key], "Deep Ford", || cmd("fill teapot with water"), || within("quantity of water", "china teapot"));
undisturbed([teapot, blue, key], "Circular Room", || {
    ride("Top of Well", "drop water");
    walk("Tea Room");
    cmds("drop teapot; get red, blue and green cake; eat green; e; put red cake in pool; get candy; w; eat blue cake");
}, || carry("package of candy") && in_room("Tea Room"));
undisturbed([teapot, blue, key, candy, portrait], "Tea Room", || {
    walk("Top of Well");
    cmd("robot, northeast and south");
    walk("Dingy Closet");
    cmds("get red sphere; robot, lift cage; get red sphere; robot, north and press triangular button");
    walk("Top of Well");
    ride("Circular Room", "fill teapot");
    cmd("drop portrait and teapot");
}, || carry("red crystal sphere") && holder("robot") == "Machine Room");

// Three spheres summon the demon.
undisturbed([candy, key], "Guarded Room",
    || cmds("give candy to lizard; unlock door with gold key; open door"),
    || opened("door"));
undisturbed([sword, blue, red], "Wizard's Workshop", || {
    cmds("put blue sphere in sapphire stand; put red sphere in ruby stand; w; w");
    cmds("throw sword at aquarium; get clear sphere; e; e; put clear sphere in diamond stand");
    cmds("get black sphere; s; put black sphere on pentagram");
}, || within("demon", "Pentagram Room"));

// The treasures at hand.
pay([key]);
at("Dragon's Lair", ["open chest"]);
pay([["golden dragon statuette", "statuette"], ["pearl necklace", "necklace"], ["fancy violin", "violin"]]);

pay([portrait, ["stack of zorkmid bills", "bills"], ["ruby", "ruby"]]);

fetch("newspaper");
fetch("matchbook");
walk("Volcano Bottom");
cmds("get in basket; open receptacle");
