// Zork II
//
// Every task leaves everything but the lamp behind and fetches what it needs. The Wizard's spells
// end once the demon stands in his pentagram, and the demon takes the treasures in any order.
// Until then a stage that a spell would ruin starts only when none will come.

story("39e3a8bda879e9296ac05c8bdcdae12a1a6fb447a1ef531838e82cfa2db210ac");
player("#4");
win("pc=acfb");
// Global 85 counts deaths, and each costs ten points.
lose(|| peek(85) > 0);

/// Keep clear of the topiary, whose animals attack on a random number. The way out of the Low Room is
/// southeast, or random once the robot has moved the spin there from the Carousel Room.
fn walk(place) {
    while place == "Tea Room" && ["Low Room", "Machine Room", "Dingy Closet"].contains(room()) {
        walk("Low Room", []);
        cmd("se");
    }
    // While the Carousel Room spins, every way out of it leads to one room, another on each turn.
    loop {
        try { walk(place, ["Topiary"]); break; } catch { walk("Carousel Room", ["Topiary"]); cmd("n"); }
    }
}

/// Global 14 numbers the Wizard's spell while it lasts.
fn spellbound() { peek(14) > 0 }

fn light_lamp() {
    if !carry("lamp") && here("lamp") { cmd("get lamp"); }
    if carry("lamp") && !flag("lamp", 19) { cmd("turn on lamp"); }
}

/// The lamp lasts 450 turns, so save it while nothing else happens. It must burn when the Wizard
/// makes the player drop it or flee.
fn idle() {
    let burning = carry("lamp") && flag("lamp", 19);
    let ways = if burning { ["turn off lamp", "wait"] } else { ["wait", "turn on lamp"] };
    if !choose(ways, || carry("lamp") && peek(85) == 0) { cmd("wait"); }
}

fn outlast_spell() {
    while spellbound() { idle(); }
    light_lamp();
}

/// Take a stage from a room, carrying some items, once it will reach its goal without a spell or a
/// death. Until then a spell may move the player or their belongings.
fn undisturbed(items, room, stage, done) {
    let run = || {
        lose(|| spellbound() || peek(85) > 0);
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
    lose(|| peek(85) > 0);
}

/// Water weighs the bucket down or lets it rise.
fn ride(to, command) {
    while !in_room(to) {
        cmd(if within("cretin", "wooden bucket") { command } else { "get in bucket" });
    }
    cmd("get out of bucket");
}

/// The dragon follows whoever annoys it, and drowns when it meets the ice.
fn lure_dragon() {
    walk("huge red dragon");
    while !within("huge dead dragon", "Deep Ford") {
        if here("huge red dragon") {
            cmd("hit dragon with sword");
            cmd(if in_room("Cool Room") { "w" } else { "s" });
        } else {
            walk("huge red dragon");
        }
    }
}

/// The princess (#204) leaves at once when the chest wakes her. The unicorn gives its key to her escort.
/// The Wizard's ferocity (spell 8) would turn on her, so do not wait beside her.
fn escort_princess() {
    walk("Dragon's Lair");
    while within("#204", "Dragon's Lair") { cmd("open chest"); }
    while !carry("delicate gold key") {
        if here("delicate gold key") { cmd("get gold key"); }
        else if within("#204", room()) { cmd("wait"); }
        else { walk("#204"); }
    }
}

fn land(ledge, beside) {
    while !in_room(ledge) { cmd(if in_room(beside) { "w" } else { "wait" }); }
    cmds("tie wire to hook; get out of basket");
}

/// Bring something from above the well, going up with water and down without it.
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
    undisturbed([teapot, prize], "Tea Room", || {
        walk("Top of Well");
        ride("Circular Room", "fill teapot");
    }, || true);
}

/// Global 17 is set once the demon has his fee of ten treasures.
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
avoid(|| peek(85) > 0 || spellbound() && in_room("Topiary"), ["wait", "look"]);
on("spell", || spellbound(), || outlast_spell());
let blue = ["blue crystal sphere", "blue sphere"];
let red = ["red crystal sphere", "red sphere"];
let key = ["delicate gold key", "gold key"];
let candy = ["package of candy", "candy"];
let club = ["wooden club", "club"];

task("dragon", [], || trip(|| undisturbed([["sword", "sword"]], "Marble Hall", || lure_dragon(), || true)));

task("princess", ["dragon"], || trip(|| undisturbed([], "Dragon Room", || escort_princess(), || true)));

task("blue sphere", [], || trip(|| {
    undisturbed([["china teapot", "teapot"], ["place mat", "mat"], ["letter opener", "opener"]], "Tiny Room", || {
        cmds("open lid; put mat under door; put opener in keyhole; remove opener; drop opener; pull mat; get rusty key");
        cmds("unlock door with rusty key; open door; drop rusty key; n; get blue sphere");
    }, || carry("blue crystal sphere"));
}));

task("riddle", [], || trip(|| at("Riddle Room", ["answer \"a well\""])));

// Floating or falling at the Top of Well is fatal.
task("candy", ["riddle"], || trip(|| up_well(candy, || {
    cmds("drop teapot; get red, blue and green cake; eat green; e; put red cake in pool; get candy; w; eat blue cake");
}, || in_room("Tea Room"))));

task("red sphere", ["riddle"], || trip(|| up_well(red, || {
    walk("Low Room");
    cmd("robot, east and south");
    walk("Dingy Closet");
    cmds("get red sphere; robot, lift cage; get red sphere; robot, north and press triangular button");
}, || holder("robot") == "Machine Room")));

// The club lies on a baseball diamond, which opens the way down to whoever runs its bases.
// Global 40 counts them, and global 41 is set when the way opens.
task("club", [], || trip(|| undisturbed([], "Stairway", || {
    cmd("d");
    while peek(40) != 1 { cmd("sw"); }
    cmds("se; ne; nw; sw");
    fetch("wooden club", "club");
    walk("Stairway");
}, || peek(41) == 1)));

task("lizard", ["candy", "princess"], || trip(|| undisturbed([candy, key], "Guarded Room",
    || cmds("give candy to lizard; unlock door with gold key; open door"),
    || flag("door partly covered in cobwebs", 11))));

// Three spheres summon the demon.
task("demon", ["lizard", "blue sphere", "red sphere", "club"], || trip(|| {
    undisturbed([club, blue, red], "Wizard's Workroom", || {
        cmds("put blue sphere in sapphire stand; put red sphere in ruby stand; w");
        cmds("turn off lamp; throw club at aquarium; get clear sphere; e; put clear sphere in diamond stand");
        cmds("get black sphere; s; put black sphere on pentagram");
    }, || within("demon", "Pentagram Room"));
    cmds("n; turn on lamp");
}));

task("key", ["demon"], || trip(|| pay([key])));
task("ruby", ["demon"], || trip(|| pay([["ruby", "ruby"]])));
task("violin", ["demon"], || trip(|| {
    at("Carousel Room", ["open box"]);
    pay([["fancy violin", "violin"]]);
}));
task("statuette", ["demon"], || trip(|| {
    at("Dragon's Lair", ["open chest"]);
    pay([["golden dragon statuette", "statuette"]]);
}));
task("necklace", ["demon"], || trip(|| pay([["pearl necklace", "necklace"]])));

// The newspaper burns for one flight, and the balloon passes the narrow ledge first.
task("balloon", ["demon"], || trip(|| {
    fetch("newspaper");
    fetch("matchbook");
    fetch("brick");
    fetch("black string", "string");
    walk("Volcano Bottom");
    cmds("open receptacle; put newspaper in receptacle; get in basket; strike match; burn newspaper");
    land("Narrow Ledge", "Volcano Near Small Ledge");
    at("Library", ["open purple book"]);
    fetch("Flathead stamp", "stamp");
    fetch("priceless zorkmid", "zorkmid");
    at("Narrow Ledge", ["put string in brick", "get in basket", "untie wire"]);
    land("Wide Ledge", "Volcano Near Wide Ledge");
    at("Dusty Room", ["put brick in hole", "light match", "burn string", "n"]);
    fetch("gaudy crown", "crown");
    at("Wide Ledge", ["get in basket", "close receptacle", "untie wire"]);
    wait_until(|| in_room("Volcano Bottom"));
    cmd("get out of basket");
    pay([["gaudy crown", "crown"], ["Flathead stamp", "stamp"], ["priceless zorkmid", "zorkmid"]]);
}));

// The curtain leads to where the player last came from.
task("bank", ["demon"], || trip(|| {
    fetch("portrait of J. Pierpont Flathead", "portrait");
    walk("Safety Depository");
    cmds("go through curtain; go through south wall; go through curtain; get bills; go through north wall");
    cmd("drop portrait and bills");
    walk("West Teller's Room");
    walk("Safety Depository");
    cmds("get portrait and bills; go through curtain; s");
    pay([["portrait of J. Pierpont Flathead", "portrait"], ["stack of zorkmid bills", "bills"]]);
}));

// The demon grants a wish for all ten treasures.
task("wand", ["key", "ruby", "violin", "statuette", "necklace", "balloon", "bank"], || trip(|| {
    walk("Pentagram Room");
    cmds("demon, give me wand; get wand");
    at("Menhir Room", ["point wand at menhir", "say \"float\""]);
}));

task("cerberus", ["wand"], || trip(|| {
    fetch("gigantic dog collar", "collar");
    at("Cerberus Room", ["put collar on dog"]);
}));

solve();

// The runes on the landing let only the bearer of the wand pass.
fetch("Wizard's magic wand", "wand");
walk("Crypt Anteroom");
cmds("open door; s; turn off lamp; open secret door; s");
