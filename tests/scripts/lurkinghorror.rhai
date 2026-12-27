// The Lurking Horror
//
// Nobody can carry everything. Every task leaves what it finds in the snow on Smith Street,
// where the urchin does not come to steal, and sets off with what it needs.

story("79f06726be1683509501ec0d31415baa9789b2ff2a4c9993659de2bc21e6bfd7");
player("#56");
win("pc=18c59");
// Global 1 is the score.
win("global:1=100");
lose(|| holds("prompt=82af") && !won());

// Global 66 is whether the player can see. Rooms with attribute 15 have their own light.
on("dark", || peek(66) == 0 && carry("flashlight") && !flag("flashlight", 15), || cmd("turn on flashlight"));
on("save", || carry("flashlight") && flag("flashlight", 15) && flag("#" + peek(0), 15), || cmd("turn off flashlight"));

// The maintenance man lets nobody past while he waxes the corridor. He always goes on to the east
// end, so he bars the way to the buildings there.
on("waxer", || here("#235") && within("#20", "#235"), || wait_until(|| !here("#235")));

/// Set off with a few things and return. Every tenth turn the urchin may move, but not to where the
/// maintenance man is. Without another way out he is gone for good, and the bolt cutter with him.
/// Listening draws a random number.
fn trip(items, body) {
    let stays = || {
        if !won() { for turn in 0..10 { cmd("wait"); } }
        holder("urchin") != "" || !within("bolt cutter", "urchin")
    };
    when_lucky(|| errand(items, body), stays, || if !choose(["wait", "listen"], stays) { cmd("listen"); });
}

/// Global 16 is how tired the player is.
fn errand(items, body) {
    walk("#185");
    cmd("drop all");
    if peek(16) >= 0 {
        walk("two liter bottle of Classic Coke");
        cmds("open fridge; get coke; drink coke");
    }
    fetch_all(items);
    body.call();
    if !won() { walk("Computer Center"); }
}

const KEY = ["master key", "master key"];
const STONE = ["smooth stone", "stone"];
const LIGHT = ["flashlight", "flashlight"];
const CROWBAR = ["crowbar", "crowbar"];
const HAND = ["human hand", "hand"];

task("stone", [], || trip([], || {
    walk("Terminal Room");
    cmds("sit on chair; turn on pc; login 872325412; password uhlersoth; click menu with mouse; click on paper");
    cmds("read page; click on more; again; again; again; d; z; get stone");
    wait_until(|| in_room("Terminal Room"));
    cmd("stand");
}));

task("key", [], || trip([], || {
    walk("Kitchen");
    cmds("open fridge; get carton; open carton; open oven; put carton in oven; close oven; press 5; press 0; press 0");
    cmds("press med; press start; wait; wait; wait; wait; wait; open oven; get carton");
    walk("hacker");
    cmds("give carton to hacker; ask hacker about keys; ask hacker for master key");
}));

task("flashlight", [], || trip([], || {
    walk("Second Floor");
    cmd("press down button");
    wait_until(|| flag("#115", 13));
    cmds("s; open panel; get flashlight; open door; n");
}));

task("gloves", [], || trip([], || {
    fetch("pair of electrician's gloves", "gloves");
    cmd("wear gloves");
}));

// The strand on the dome burns bare hands.
task("paper", ["gloves"], || trip([], || {
    walk("#210");
    cmds("u; climb rope; lower ladder; open door; out; u; remove plug; drop plug; get paper; d; in; d; d");
}));

// The cabinet cuts bare hands. The maintenance man slips on his own wax.
task("axe", ["gloves"], || trip([], || {
    walk("#218");
    cmd("get container");
    walk("#208");
    cmds("smash cabinet; get axe");
    walk("#210");
    cmds("throw axe at cord; open container; pour wax on floor; drop container");
    fetch("fire axe", "axe");
}));

// The stone drives the creature off the roof and falls to the courtyard.
task("hand", ["stone", "key", "axe"], || trip([KEY, STONE], || {
    fetch("pair of rubber boots", "boots");
    cmd("wear boots");
    walk("Top Floor");
    cmds("unlock door with master key; open door; out; u; d; throw stone at creature; u; dig in tub; get hand");
    cmds("d; in; d; s; get stone; n");
}));

task("knife", ["flashlight"], || trip([LIGHT, CROWBAR], || {
    walk("Aero Basement");
    cmds("get in forklift; start forklift; e; e; e; remove junk with forklift; again; again; again; e; get out of forklift");
    cmds("open manhole with crowbar; d");
    fetch("knife");
}));

// The elixir in the lab brings the hand to life.
task("professor", ["paper", "hand", "knife"], || trip([LIGHT, HAND, ["knife", "knife"], ["piece of paper", "piece"]], || {
    walk("#206");
    cmds("s; knock on door");
    wait_until(|| in_room("Department of Alchemy"));
    cmds("give paper to professor; s; z; z; cut line with knife; get out of pentagram");
    cmds("move bench; open trapdoor; d; open trapdoor; u; put hand in liquid; z; z; get hand; get hyrax");
    cmds("put hyrax on hand; n; open door; n; n");
}));

// The urchin drops the bolt cutter when he sees the living hand. The way south from the corridor is
// a conditional exit that walk avoids.
task("cutter", ["professor"], || trip([HAND, LIGHT], || {
    let south = ["Chemistry Building", "Department of Alchemy"];
    while within("bolt cutter", "urchin") {
        if south.contains(holder("urchin")) && !south.contains(room()) {
            walk("#206");
            cmd("s");
        } else if in_room(south[0]) && within("urchin", south[1]) {
            cmd("s");
        } else {
            try { walk("urchin", south); } catch { }
        }
        if here("urchin") { cmd("show hand to urchin"); }
    }
    fetch("bolt cutter", "cutter");
}));

// Steam from the valve drives off the rats behind the hatch. A brick has to go before a chain can
// hold on to the wall.
task("wall", ["key", "flashlight"], || trip([KEY, LIGHT, CROWBAR], || {
    walk("Tomb");
    cmds("unlock padlock with master key; get padlock; open hatch");
    walk("pressure valve");
    cmds("turn valve with crowbar; z; z; z; turn valve; close valve; e; e");
    cmds("remove brick with crowbar; remove new brick with crowbar; w; w; w; u");
}));

// The doors cannot be forced while the elevator moves.
fn pry() { while carry("fire axe") { cmd("wedge doors with axe"); } }

// The elevator tears the wall down. The axe holds its doors open until the last way down.
task("tunnel", ["wall", "axe"], || trip([["fire axe", "axe"], ["padlock", "padlock"]], || {
    walk("Computer Center");
    cmds("press down button; d; z; z");
    pry();
    cmds("d; get chain; tie chain to rod; lock it with padlock; u; put chain on hook; get axe; u; u");
    cmds("press up button; d; d; z; z; z");
    pry();
}));

// The hand shows the way through the wet tunnels and finds the power line.
task("lair", ["tunnel", "cutter"], || trip([KEY, STONE, HAND, LIGHT, ["bolt cutter", "cutter"], ["metal flask", "flask"]], || {
    walk("Basement");
    cmds("d; get axe; n; w; w; w; w; w; d; d; cut growth with cutter; d; n; d; s; s; d; open flask");
    cmds("look in flask; pour liquid on slime; unlock door with master key; open door; s; reach into pool");
    cmds("pull line; cut line with axe; again; again; get line; open metal cover; unplug coaxial cable");
    cmds("put line in socket; z; throw stone at thing; get stone");
}));

solve();
