// Mini-Zork II
//
// Release 2 cannot be won. The balloon's fire needs an open receptacle, but the bag's handler (b8d1)
// also answers for the receptacle and refuses to open it. The crown, stamp and zorkmid lie beyond
// the balloon, and without them the demon's fee of ten treasures cannot be paid. The goal is as far
// as it goes: every other treasure paid, and the refusal.
//
// Every task leaves everything but the lamp behind and fetches what it needs. The Wizard's spells
// end once the demon stands in his pentagram, and the demon takes the treasures in any order.
// Until then a stage that a spell would ruin starts only when none will come.

story("29fb04d8c2cc76ff43a137258c691a59b6e9c01cf593e5f0818d24222c79eeae");
player("#29");
// Global 134 counts the treasures paid.
win("global:134=7");
win("pc=b917");
// Global 92 counts deaths, and each costs ten points.
lose(|| peek(92) > 0);

/// Leaving the Carousel Room while it spins mostly crashes the game, which stores the exits it has
/// used in static memory (34eb). Walk once that will not happen on the way, and wait without wasting
/// the lamp. The Topiary is deadly.
fn walk(place) {
    let way = || { light_lamp(); walk(place, ["Topiary"]); true };
    for turn in 0..100 {
        if predict(|| { avoid(|| false, []); way.call() }) == true { break; }
        idle();
    }
    way.call();
}

/// Global 83 numbers the Wizard's spell while it lasts.
fn spellbound() { peek(83) > 0 }

fn light_lamp() {
    if !carry("lamp") && here("lamp") { cmd("get lamp"); }
    if carry("lamp") && !flag("lamp", 20) { cmd("turn on lamp"); }
}

/// The lamp burns out, so save it while nothing else happens. It must burn when the Wizard
/// makes the player drop it or flee.
fn idle() {
    let burning = carry("lamp") && flag("lamp", 20);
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
    let run = || {
        lose(|| spellbound() || peek(92) > 0);
        light_lamp();
        stage.call();
    };
    when_lucky(run, done, || idle(), || {
        while !(in_room(room) && items.all(|item| carry(item[0]))) {
            light_lamp();
            fetch_all(items);
            walk(room);
        }
    });
    lose(|| peek(92) > 0);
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
    while within("beautiful princess", "Dragon's Lair") { cmd("open chest"); }
    while !carry("delicate gold key") {
        if here("delicate gold key") { cmd("get gold key"); }
        else if within("beautiful princess", room()) { cmd("wait"); }
        else { walk("beautiful princess"); }
    }
}

/// Bring something from above the well, going up with water and down without it. The portrait there
/// comes along to save the lamp.
fn up_well(prize, visit, done) {
    let teapot = ["china teapot", "teapot"];
    if !within("quantity of water", "china teapot") {
        undisturbed([teapot], "Deep Ford", || cmd("fill teapot with water"), || within("quantity of water", "china teapot"));
    }
    undisturbed([teapot], "Circular Room", || {
        ride("Top of Well", "drop water");
        walk("Tea Room");
        visit.call();
    }, || carry(prize[0]) && done.call());
    let load = [teapot, prize];
    if within("portrait of J. Pierpont Flathead", "Tea Room") {
        load.push(["portrait of J. Pierpont Flathead", "portrait"]);
    }
    undisturbed(load, "Tea Room", || {
        walk("Top of Well");
        ride("Circular Room", "fill teapot");
    }, || true);
}

/// Global 87 is set once the demon has his fee of ten treasures.
fn pay(treasures) {
    fetch_all(treasures);
    hand_over(treasures, "Pentagram Room", |word| `give ${word} to demon`);
}

/// Do something that others may do before or after, and leave everything but the lamp.
fn trip(errand) {
    errand.call();
    cmd("drop all but lamp");
    light_lamp();
}

cmds("get lamp; light lamp");
// The topiary animals close in on whoever a spell keeps there.
avoid(|| peek(92) > 0 || spellbound() && in_room("Topiary"), ["wait", "look"]);
on("spell", || spellbound(), || outlast_spell());
let blue = ["blue crystal sphere", "blue sphere"];
let red = ["red crystal sphere", "red sphere"];
let key = ["delicate gold key", "gold key"];
let candy = ["package of candy", "candy"];
let sword = ["elvish sword", "sword"];

task("dragon", [], || trip(|| undisturbed([sword], "Stone Bridge", || lure_dragon(), || true)));

task("princess", ["dragon"], || trip(|| undisturbed([], "Dragon's Lair", || escort_princess(), || true)));

task("blue sphere", [], || trip(|| {
    undisturbed([["china teapot", "teapot"], ["place mat", "mat"], ["letter opener", "opener"]], "Ledge in Ravine", || {
        cmds("put mat under door; put opener in keyhole; remove opener; drop opener; pull mat; get rusty key");
        cmds("unlock door with rusty key; open door; drop rusty key; n; get blue sphere");
    }, || carry("blue crystal sphere"));
}));

task("riddle", [], || trip(|| at("Riddle Room", ["answer \"a well\""])));

// Floating or falling at the Top of Well is fatal.
task("candy", ["riddle"], || trip(|| up_well(candy, || {
    cmds("drop teapot; get red, blue and green cake; eat green; e; put red cake in pool; get candy; w; eat blue cake");
}, || in_room("Tea Room"))));

task("red sphere", ["riddle"], || trip(|| up_well(red, || {
    walk("Top of Well");
    cmd("robot, northeast and south");
    walk("Dingy Closet");
    cmds("get red sphere; robot, lift cage; get red sphere; robot, north and press triangular button");
}, || holder("robot") == "Machine Room")));

task("lizard", ["candy", "princess"], || trip(|| undisturbed([candy, key], "Guarded Room",
    || cmds("give candy to lizard; unlock door with gold key; open door"),
    || flag("door", 11))));

// Three spheres summon the demon.
task("demon", ["lizard", "blue sphere", "red sphere"], || trip(|| undisturbed([sword, blue, red], "Wizard's Workshop", || {
    cmds("put blue sphere in sapphire stand; put red sphere in ruby stand; w; w");
    cmds("throw sword at aquarium; get clear sphere; e; e; put clear sphere in diamond stand");
    cmds("get black sphere; s; put black sphere on pentagram");
}, || within("demon", "Pentagram Room"))));

task("key", ["demon"], || trip(|| pay([key])));
task("ruby", ["demon"], || trip(|| pay([["ruby", "ruby"]])));
task("bills", ["demon"], || trip(|| pay([["stack of zorkmid bills", "bills"]])));
task("violin", ["demon"], || trip(|| pay([["fancy violin", "violin"]])));
task("necklace", ["demon"], || trip(|| pay([["pearl necklace", "necklace"]])));
task("statuette", ["demon"], || trip(|| {
    at("Dragon's Lair", ["open chest"]);
    pay([["golden dragon statuette", "statuette"]]);
}));
task("portrait", ["demon"], || trip(|| pay([["portrait of J. Pierpont Flathead", "portrait"]])));

solve();

walk("Volcano Bottom");
cmds("get in basket; open receptacle");
