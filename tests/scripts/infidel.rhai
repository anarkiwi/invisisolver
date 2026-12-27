// Infidel
//
// Below ground the open knapsack stands in the Chamber of Ra and collects what the tomb needs.

story("739570dd8c998a7e9bc9fd4e016139e2c5679e47d6feab2daeb1bca0bc0c23b7");
player("#223");
win("pc=db23");
lose(|| holds("pc=7d02"));
watch("pc=7d02");

fn stash(words) {
    walk("knapsack");
    cmd(`put ${words} in knapsack`);
}

/// Take one of the ways down from the Chamber of Ra: north on the rope, south to the barge and the
/// temple, or west to the rooms of cubes.
fn down(way, place) {
    walk("Chamber of Ra");
    cmd(way);
    walk(place);
}

// Global 151 counts the turns of the torch, which goes out at 175 without more liquid.
upkeep("torch", || peek(151) > 100, || {
    if carry("knapsack") { cmd("drop knapsack"); }
    fetch("pink jar", "jar");
    cmds("open jar; pour liquid on torch; close jar");
    stash("jar");
});

// Global 57 is the thirst, deadly at 400, which grows only in the sun.
upkeep("water", || peek(57) > 250, || {
    walk("River Bank");
    cmd("drink water");
});

cmd("get out of cot");

task("map", [], || {
    fetch("pick axe", "pickaxe");
    walk("Your Tent");
    cmds("smash padlock with pickaxe; remove padlock; open trunk; get beef; get map; eat beef");
});

// The map wraps a stone cube, the key to the pyramid.
task("pyramid", ["map"], || {
    fetch("shovel");
    walk("#54");
    for digs in 0..5 { cmd("dig in sand"); }
    cmds("open map; insert cube in opening; drop shovel");
});

task("torch", ["pyramid"], || {
    walk("Fire Pit");
    cmd("get matchbook");
    fetch("knapsack");
    walk("Chamber of Ra");
    cmds("drop knapsack; open jar; get torch; dip torch in liquid; close jar");
    // An open matchbook may catch fire.
    cmds("open matchbook; get match; close matchbook; strike match; light torch; put jar in knapsack; drop matchbook");
});

// The knapsack opens only when it is put down.
task("canteen", [], || {
    if !within("knapsack", "Chamber of Ra") {
        fetch("knapsack");
        walk("River Bank");
        cmd("drop knapsack");
    }
    fetch("canteen");
    walk("River Bank");
    cmds("open canteen; fill canteen; close canteen");
    stash("canteen");
});

task("golden chalice", ["torch"], || {
    down("s", "golden chalice");
    cmd("get golden chalice");
    stash("golden chalice");
});

task("silver chalice", ["torch"], || {
    down("s", "silver chalice");
    cmd("get silver chalice");
    stash("silver chalice");
});

// Only free hands can lift the beam, and the barge burns under a torch that stands in no vessel.
task("beam", ["torch"], || {
    fetch("golden chalice");
    down("s", "West End of Hold");
    cmds("put torch in golden chalice; remove shim; drop all; raise beam; get all; drop shim; get torch");
    fetch("wooden beam", "beam");
    walk("Chamber of Ra");
    cmd("drop beam");
    stash("golden chalice");
});

// The rope is the way down to the round room, where the falling statue loses its head.
task("statue", ["torch"], || {
    walk("Chamber of Ra");
    cmds("get rope; tie rope to altar; throw rope north");
    down("n", "Circular Room");
    cmd("push statue");
});

// The statue and its head in one hallway outweigh the door of the opposite one.
fn cluster(words, there, back) {
    down("n", "Circular Room");
    fetch("broken head", "head");
    let ways = #{ "#125": "nw", "#127": "ne", "#129": "sw", "#131": "se" };
    for hallway in ways.keys() {
        if in_room(hallway) { cmd("roll statue " + ways[hallway]); }
    }
    cmds(`roll statue ${back}; drop head; ${there}; ${there}; ${there}; get ${words}`);
    stash(words);
}
task("ruby cluster", ["statue"], || cluster("ruby cluster", "ne", "sw"));
task("emerald cluster", ["statue"], || cluster("emerald cluster", "sw", "ne"));
task("opal cluster", ["statue"], || cluster("opal cluster", "se", "nw"));
task("diamond cluster", ["statue"], || cluster("diamond cluster", "nw", "se"));

task("bricks", ["torch"], || {
    fetch("pick axe", "pickaxe");
    down("w", "#98");
    cmds("remove first brick; drop first brick; remove third brick; drop third brick; remove fifth brick; drop fifth brick");
    walk("Bottom of Stairs");
    cmd("hit plaster with pickaxe");
});

// The beam bridges the pit before the door.
task("antechamber", ["beam", "bricks"], || {
    fetch("pick axe", "pickaxe");
    fetch("wooden beam", "beam");
    down("w", "#187");
    cmds("insert beam in niches; stand on beam; hit plaster with pickaxe; open door; w");
});

// The beam also holds the stones that would crush whoever enters. Without it over the pit nobody
// comes back from here.
task("annex", ["antechamber", "canteen", "silver chalice", "ruby cluster", "emerald cluster", "opal cluster", "diamond cluster"], || {
    fetch("knapsack");
    down("w", "#192");
    cmds("get beam; s; put beam across doorway; open door; w; drop knapsack; get diamond; get ruby; get emerald; get opal");
    cmds("put diamond cluster in first hole; insert ruby cluster in second hole");
    cmds("insert emerald cluster in third hole; insert opal cluster in fourth hole; open slab");
    cmds("get book; get knapsack; e; get beam");
});

task("burial chamber", ["annex"], || {
    fetch("wooden beam", "beam");
    fetch("pick axe", "pickaxe");
    walk("#195");
    cmds("put beam under lintel; break seal with pickaxe; open door");
});

task("treasury", ["burial chamber"], || {
    fetch("knapsack");
    walk("Treasury");
    cmds("drop knapsack; get canteen; get silver chalice; get golden chalice; put golden chalice on left disc");
    cmds("put silver chalice on right disc; open canteen; pour water in silver chalice; get scarab");
});

task("sarcophagus", ["treasury"], || {
    walk("Burial Chamber");
    cmds("put book in large recess; put scarab in small recess");
    cmds("turn neith; turn selkis; turn isis; turn nephthys; open quartz cover");
});

solve();
