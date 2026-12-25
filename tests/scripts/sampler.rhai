// Infocom Sampler
//
// The menu offers four excerpts and comes back after each. The full ending finishes all four,
// each with every point: 35 for Zork I and 15 for the others. Trinity leaves a pocket on the player
// that fills the chimney in Zork I, so Zork I comes first.

story("7ab731bcba8dc5b3e28f825a45a6aa09097dcd79b4dd8077da7f155ce724faa1");
win("pc=1c421");
win("global:1=15");
watch("pc=f426");
watch("pc=184c5");
watch("pc=14091");

// The death routine ends an excerpt.
watch("pc=bf95");
let died = || holds("pc=bf95");
lose(died);

/// Play an excerpt to its ending with every point. Global 1 holds the score.
fn finish(play, ending, points) {
    play.call();
    if !holds(ending) || peek(1) != points { throw `${ending} not reached with ${points} points`; }
}

let tutorial = || {
    cmds("look; look; inventory; read sign; e; w; w; w; n");
    // The gravedigger pulls the player out of the grave.
    wait_until(|| !here("gravedigger"));
    cmds("d; get bone; u; s; e; e; e; give bone to poodle; n");
};

let zork = || {
    cmds("look; n; n; u; get egg; d; s; e; open window; w; w; open case; put egg in case");
    cmds("get lamp; move rug; open trap door; turn on lamp; d");
    // The chimney admits the lamp and one more thing.
    cmds("s; e; get painting; n; u; w; put painting in case; get sword; open trap door; d; n");
    let strike = || cmd("kill troll with sword");
    while !holds("pc=184c5") {
        if !carry("sword") { cmd("get sword"); }
        else { choose([strike, "wait", "look", "inventory"], || !died.call()); }
    }
};

let trinity = || {
    cmds("look; e; get ball; n; n; wait; throw ball at umbrella; get umbrella; w; w; s; wait");
    cmds("buy bag; get bag; get coin; feed birds");
    // A bird takes the ruby from the crumbs, and the wind turns west.
    wait_until(|| holds("set=#51,3"));
    cmds("n; push pram east; push pram east; push pram south");
    cmds("open pram; get in pram; open umbrella; e");
    // The missile falls slowly, and the door appears below it.
    wait_until(|| holds("set=white door,18"));
    cmd("e");
};

let phobos = || {
    cmds("look; look; nw; urinate");
    wait_until(|| in_room("Cell"));
    cmds("get flashlight; turn on flashlight; open door; s; open south door; s; n; u; n; enter circle");
};

cmds("look; i");
finish(tutorial, "pc=f426", 15);
cmds("quit; z");
finish(zork, "pc=184c5", 35);
cmds("quit; t");
finish(trinity, "pc=14091", 15);
cmds("quit; l");
finish(phobos, "pc=1c421", 15);
