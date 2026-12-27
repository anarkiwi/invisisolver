// Sorcerer
//
// Every task starts from anywhere with the glowing spell book and what was found so far.

story("8f8522b06a97414d9f682a6c531cdf868b53518693429310a4089446b6012654");
player("#223");
win("pc=16806");
lose(|| holds("prompt=78ef") && !won());

/// Global 12 is fatigue, below zero when there is none to sleep off. Two levels up it confuses the
/// spells learned, and sleep takes them away, so rest before learning any.
fn rest() { if peek(12) >= 0 { cmd("sleep"); } }

/// Take a stage that leads to a condition before the spells it learns are confused.
fn refreshed(stage, done) {
    rest();
    when_lucky(stage, done, || { cmd("wait"); rest(); });
}

/// Go to things and take them. The load limit shrinks with fatigue.
fn take(items) {
    for item in items {
        while !carry(item[0]) {
            walk(item[0]);
            cmd("get " + item[1]);
            if !carry(item[0]) { rest(); }
        }
    }
}

/// The drawbridge collapses in the end.
fn walk(place) { walk(place, ["Drawbridge"]); }

task("wake", [], || cmds("wait; frotz book; get up"));

// The potion stills hunger and thirst for good.
task("potion", ["wake"], || {
    fetch("ochre vial", "ochre vial");
    cmds("open ochre vial; drink ochre potion; drop ochre vial");
});

// The matchbook orders the vilstu potion. The messenger rings only once, soon after waking, so there
// is no time to open the trunk first.
task("vilstu", ["wake"], || {
    fetch("depleted matchbook", "matchbook");
    walk("Lobby");
    cmds("open receptacle; put matchbook in receptacle");
    wait_until(|| within("orange vial", "receptacle"));
    cmds("open receptacle; get orange vial");
});

task("meef", ["wake"], || {
    walk("Library");
    cmds("get scroll; gnusto meef spell");
});

// Global 26 is the next button of the code.
task("trunk", ["vilstu"], || {
    walk("Cellar");
    wait_until(|| flag("sturdy trunk", 15), || cmd(`press ${["black", "gray", "red", "purple", "white"][peek(26) - 1]} button`));
    cmd("get scroll");
});

// Nobody comes back from there to the Guild Hall.
task("aimfiz", ["potion", "meef", "trunk"], || cmd("aimfiz belboz"));

task("fweep", ["aimfiz"], || {
    walk("River Bank");
    refreshed("learn pulver; pulver river; d", || in_room("River Bed"));
    cmd("ne");
    take([["pile of bat guano", "guano"], ["soiled scroll", "scroll"]]);
    cmd("gnusto fweep spell");
});

task("coin", ["aimfiz"], || {
    walk("Edge of Chasm");
    refreshed("learn izyuk; again; izyuk me; w; w; n; get coin; s; e; izyuk me; e; e",
        || carry("zorkmid coin") && in_room("Crater"));
});

// Only a bat can fly through the maze. It carries nothing, so the scroll goes down the hole.
task("swanzo", ["fweep", "coin"], || {
    take([["zorkmid coin", "coin"]]);
    walk("Toll Gate");
    cmds("wake gnome; give coin to gnome; search gnome");
    walk("Outside Glass Arch");
    refreshed(|| {
        cmds("learn fweep; again; again; again; again; drop all; e; fweep me; n; e; s; s; w; d; e; e");
        cmds("n; n; u; u; s; e; get scroll; put it in hole; fweep me; w; w; s; e; d; d; w");
        cmds("w; u; u; n; n; d; e; fweep me; s; e; n; d; w; s; w; u; w; wait; wait");
    }, || in_room("Outside Glass Arch"));
    rest();
    cmd("get all");
    take([["parchment scroll", "parchment scroll"]]);
    cmd("gnusto swanzo spell");
});

// The flag hides a vial, and the guano drives the ants out of the cannon.
task("yonk", ["fweep"], || {
    take([["pile of bat guano", "guano"]]);
    walk("Forest Edge");
    refreshed("learn izyuk; e; izyuk me; ne; se; e", || in_room("Parade Ground"));
    cmds("lower flag; examine it; get aqua vial; e; put guano in cannon");
    take([["ordinary scroll", "scroll"]]);
    walk("Fort Entrance");
    refreshed("learn izyuk; izyuk me; nw; sw; w", || in_room("Forest Edge"));
});

// The park keeps the coin for good. The aqua potion gives the arm to win at the booth.
task("malyon", ["swanzo", "yonk"], || {
    take([["zorkmid coin", "coin"], ["aqua vial", "aqua vial"]]);
    walk("Park Entrance");
    cmds("w; give coin to gnome; w; w; s; open aqua vial; drink potion; drop aqua vial; get ball; throw it at rabbit");
    must("gnusto malyon spell", || within("malyon spell", "spell book"));
});

task("dragon", ["malyon"], || {
    take([["ordinary scroll", "ordinary scroll"], ["orange vial", "orange vial"]]);
    walk("Hall of Carvings");
    cmd("yonk malyon spell");
    refreshed("learn malyon; malyon dragon; s", || in_room("Sooty Room"));
});

// The combination in global 52 closes a circle in time: whoever hears it from the elder twin
// must come back to tell it to the younger.
task("twin", ["dragon"], || {
    // Tired hands slip off the rope.
    refreshed(|| {
        cmds("open orange vial; frotz me; e; drink potion");
        cmds("throw all but book into lower chute; give book to twin; e");
        cmd("turn dial to " + peek(52));
        cmds("open door; e; get rope; u; nw; get timber; nw; w; tie rope to timber");
        cmds("put timber across chute; throw rope into chute; d; get shimmering scroll");
    }, || carry("shimmering scroll"));
    cmds("golmac me; open lamp; get smelly scroll; d; wait; wait");
    cmd(`say to twin "the combination is ${peek(52)}"`);
    cmds("d; wait");
});

task("suit", ["twin"], || {
    refreshed("learn meef; drop all; e; d; meef weeds; open crate; get suit; u; w", || carry("grue suit"));
    cmd("get all");
});

task("belboz", ["suit"], || {
    walk("Mouth of River");
    refreshed("learn meef; learn swanzo; meef vines; w; w; open white door; vardik me; swanzo belboz", || won());
});

solve();
