// Zork II
//
// Once the demon stands in his pentagram the Wizard casts no more spells, so the balloon and the
// bank come after him. Earlier stages that a spell would ruin start only when none will come.

story("39e3a8bda879e9296ac05c8bdcdae12a1a6fb447a1ef531838e82cfa2db210ac");
win("pc=acfb");
// Global 85 counts deaths, and each costs ten points.
lose(|| peek(85) > 0);

/// Global 14 numbers the Wizard's spell while it lasts.
fn spellbound() { peek(14) > 0 }

fn light_lamp() {
    if !carry("lamp") && here("lamp") { cmd("get lamp"); }
    if carry("lamp") && !lit("lamp") { cmd("turn on lamp"); }
}

/// The lamp lasts 450 turns, so save it while nothing else happens. It must burn when the Wizard
/// makes the player drop it or flee.
fn idle() {
    let burning = carry("lamp") && lit("lamp");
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
    let run = || { light_lamp(); stage.call(); };
    let trial = || {
        lose(|| spellbound() || peek(85) > 0);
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

/// Global 17 is set once the demon has his fee of ten treasures.
fn pay(treasures) {
    for item in treasures { fetch(item[0], item[1]); }
    walk("Pentagram Room");
    for item in treasures { cmd(`give ${item[1]} to demon`); }
}

cmds("get lamp and sword; light lamp");
// The topiary animals close in on whoever a spell keeps there.
avoid(|| peek(85) > 0 || spellbound() && in_room("Topiary"), ["wait", "look"]);
on("spell", || spellbound(), || outlast_spell());
let teapot = ["china teapot", "teapot"];
let blue = ["blue crystal sphere", "blue sphere"];
let red = ["red crystal sphere", "red sphere"];
let key = ["delicate gold key", "gold key"];
let candy = ["package of candy", "candy"];
let club = ["wooden club", "club"];

undisturbed([["sword", "sword"]], "Marble Hall", || lure_dragon(), || true);
cmd("drop sword");

undisturbed([teapot, ["place mat", "mat"], ["letter opener", "opener"]], "Tiny Room", || {
    cmds("open lid; put mat under door; put opener in keyhole; remove opener; drop opener; pull mat; get rusty key");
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
undisturbed([], "Low Room", || {
    cmd("robot, east and south");
    walk("Dingy Closet");
    cmds("get red sphere; robot, lift cage; get red sphere; robot, north and press triangular button");
}, || carry("red crystal sphere") && holder("robot") == "Machine Room");
undisturbed([teapot, blue, red, key, candy], "Tea Room", || {
    walk("Top of Well");
    ride("Circular Room", "fill teapot");
}, || true);

// The club lies on a baseball diamond, which opens the way down to whoever runs its bases.
// Global 40 counts them, and global 41 is set when the way opens.
undisturbed([], "Stairway", || {
    cmd("d");
    while peek(40) != 1 { cmd("sw"); }
    cmds("se; ne; nw; sw");
    fetch("wooden club", "club");
    walk("Stairway");
}, || peek(41) == 1);

// Three spheres summon the demon.
undisturbed([candy, key], "Guarded Room",
    || cmds("give candy to lizard; unlock door with gold key; open door"),
    || opened("door partly covered in cobwebs"));
undisturbed([club, blue, red], "Wizard's Workroom", || {
    cmds("put blue sphere in sapphire stand; put red sphere in ruby stand; w");
    cmds("turn off lamp; throw club at aquarium; get clear sphere; e; put clear sphere in diamond stand");
    cmds("get black sphere; s; put black sphere on pentagram");
}, || within("demon", "Pentagram Room"));
cmds("n; turn on lamp");

// Two trips for the treasures at hand.
pay([key]);
at("Carousel Room", ["open box"]);
at("Dragon's Lair", ["open chest"]);
pay([["golden dragon statuette", "statuette"], ["pearl necklace", "necklace"], ["fancy violin", "violin"]]);

// The balloon. Nothing the player does while waiting changes the luck of the draw now, so keep
// clear of the topiary, whose animals attack on a random number.
walk("Gazebo", ["Topiary"]);
fetch("newspaper");
fetch("matchbook");
walk("Marble Hall", ["Topiary"]);
fetch("brick");
fetch("black string", "string");
fetch("ruby");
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
pay([["gaudy crown", "crown"], ["Flathead stamp", "stamp"], ["priceless zorkmid", "zorkmid"], ["ruby", "ruby"]]);

// The bank. The curtain leads to where the player last came from.
let portrait = "portrait of J. Pierpont Flathead";
let bills = "stack of zorkmid bills";
fetch(portrait, "portrait");
walk("Safety Depository");
cmds("go through curtain; go through south wall; go through curtain; get bills; go through north wall");
cmd("drop portrait and bills");
walk("West Teller's Room");
walk("Safety Depository");
cmds("get portrait and bills; go through curtain; s");
pay([[portrait, "portrait"], [bills, "bills"]]);

cmds("demon, give me wand; get wand");
at("Menhir Room", ["point wand at menhir", "say \"float\""]);
fetch("gigantic dog collar", "collar");
at("Cerberus Room", ["put collar on dog"]);
walk("Crypt Anteroom");
cmds("open door; s; turn off lamp; open secret door; s");
