// Hollywood Hijinx
//
// A treasure counts once it has been taken, and may stay where it is after that. The tenth, whichever
// it is, uncovers the peg that leads to the end.

story("39845a4c71ed6fd97be3fec337bc49545c8ac7ddd33547128a94bc53ae6c958f");
player("#52");
win("pc=15994");
lose(|| holds("prompt=99b2") && !won());

/// Global 140 counts the treasures.
fn treasure(room, word) {
    walk(room);
    cmds(`get ${word}; drop ${word}`);
    if peek(140) == 10 { cmd("get chipped peg"); }
}

/// The closet and its shaft lead elsewhere whenever it has moved, so they are no way through.
fn walk(place) { walk(place, ["Closet", "Top of Closet", "Shaft Bottom"]); }

/// Do something in the closet. Global 108 is the floor it is on.
fn closet(commands) {
    walk("#" + peek(108));
    cmds("open closet door; in; " + commands);
}

/// The computer takes the seven cards in any order.
fn insert(color) {
    walk("Cellar");
    if !flag("computer", 20) { cmd("turn on computer"); }
    cmd(`insert ${color} card in slot`);
}

cmds("turn statue west; turn statue east; turn statue north; n; open door; n; turn on flashlight");

task("staircase", [], || {
    closet("pull third peg; open door; out; turn newel");
    closet("pull second peg; open door; out");
});

task("ring", [], || {
    walk("Game Room");
    cmds("press green; press green; press green; press black; press black; press white; press white");
    cmds("press green; press green; press green; press black; press blue; press green; press green");
    cmds("press green; press red; press red; press red");
    treasure("Game Room", "ring");
});

task("safe", [], || {
    walk("Hallway");
    cmds("look behind painting; turn dial right 3; turn dial left 7; turn dial right 5; open safe");
    treasure("Hallway", "grater");
});

task("green card", ["safe"], || {
    fetch("green punch card", "green card");
    insert("green");
});

task("violet card", [], || {
    walk("Parlor");
    cmds("open piano; get violet card");
    insert("violet");
});

task("yellow card", [], || {
    fetch("yellow punch card", "yellow card");
    insert("yellow");
});

task("orange card", [], || {
    walk("Game Room");
    cmds("unlock door; open patio door; n; get orange card");
    insert("orange");
});

task("red card", ["staircase"], || {
    walk("Upstairs Bathroom");
    cmds("look under mat; get red card");
    insert("red");
});

// The hole of the brick is a foothold in the chimney.
task("indigo card", [], || {
    walk("Fireplace");
    cmds("remove brick; get indigo card");
    insert("indigo");
});

task("blue card", [], || {
    walk("Cellar");
    cmds("open closet door; s; get blue card; n");
    insert("blue");
});

task("toupee", ["red card", "orange card", "yellow card", "green card", "blue card", "indigo card", "violet card"], || {
    walk("Living Room");
    cmd("dial 576-3190");
    treasure("Cellar", "toupee");
});

// The story picks the song when its name appears on the screen.
task("song", [], || {
    walk("Projection Booth");
    cmds("get film and slide; remove cap; drop it; turn on slide projector; insert slide in it");
    cmds("focus slide lens; insert film in film projector; turn on film projector; examine screen");
});

// Global 100 numbers the song, which opens the trapdoor.
task("meter", ["song"], || {
    let songs = ["Yesterday", "Greensleeves", "Camelot", "Stardust", "Misty", "People", "Feelings", "Tomorrow", "Tonight", "Oklahoma"];
    walk("Parlor");
    cmd("play " + songs[peek(100)]);
    cmds("push piano north; d; s; get pillar; drop it; n; u; push piano south; push piano south; d; n");
    treasure("Small Passage", "meter");
});

task("penguin", ["indigo card"], || {
    walk("Fireplace");
    cmds("drop all but flashlight; u; u; u; e; d");
    treasure("#50", "penguin");
    cmds("u; w; d; d; d");
});

task("finch", ["staircase"], || {
    walk("Upstairs Hall, East");
    cmds("get sack; open window; open sack");
    treasure("Upstairs Hall, East", "finch");
    cmd("w");
});

task("stamp", [], || {
    let way = ["n", "w", "n", "w", "n", "w", "s", "w", "w", "n", "w", "s", "e", "s", "e", "n", "e", "s", "w",
        "n", "w", "s", "w", "n", "w", "s", "w", "n", "e", "n", "e", "n", "e", "e", "n", "e", "s", "e", "e", "s",
        "e", "n", "e", "n", "e", "s", "s", "s", "w", "w", "s", "e", "n", "w", "s"];
    let back = #{ n: "s", s: "n", e: "w", w: "e" };
    fetch("shovel");
    walk("Entrance to Hedge Maze");
    for step in way { cmd(step); }
    cmd("dig in ground");
    treasure("#143", "stamp");
    way.reverse();
    for step in way { cmd(back[step]); }
});

task("mask", [], || {
    fetch("matchbox");
    walk("Cannon Emplacement");
    cmds("get ball; put it in cannon; open matchbox; get red match; light it; light fuse with match");
    cmd("open compartment");
    treasure("Cannon Emplacement", "mask");
});

// The skis go down the broken stairs once, and only the hatch above the shelter leads back up. The
// flashlight would not survive the water, but a match in wax does.
task("film", [], || {
    closet("get skis; out");
    fetch("red wax statuette", "red statuette");
    walk("Top Landing");
    cmds("drop flashlight; wear skis; d; remove skis; drop them; get match; light candle with fire");
    cmds("put match in wax; s; w; dive; d; d; w; u; u; n; light match; light candle with match; n; u");
    cmds("pull chain; burn rope with candle; enter right end of plank; wait; drop all but candle");
    cmds("get ladder; put it in hole; d; get ladder; hang it on hooks");
    cmds("turn dial left 4; turn it right 5; turn it left 7; open safe");
    treasure("Bomb Shelter", "film");
    cmds("u; u; e; e; get flashlight");
});

task("hydrant", ["staircase"], || {
    closet("get bucket; out");
    walk("Garden, North");
    cmd("fill bucket with water");
    // The bucket holds the peg down until it has leaked, and then the closet lifts whoever stands on top.
    closet("hang bucket on third peg; out; u; open door; in");
    let floor = peek(108);
    wait_until(|| peek(108) != floor);
    cmds("open door; n; open panel; open trunk");
    treasure("Attic", "hydrant");
    cmd("d");
});

task("Herman", ["ring", "toupee", "meter", "penguin", "finch", "stamp", "mask", "film", "hydrant"], || {
    closet("put chipped peg in hole");
    // The props break; the third blow fells Herman, and the saw is then two turns away.
    let props = #{
        "gun": "gun", "big stick": "stick", "hairy club": "club", "glowing mop": "mop", "giant nail clippers": "clippers",
        "elvish sword of great antiquity": "sword", "salivating hedge shears": "shears",
    };
    // Global 155 counts the blows.
    for prop in props.keys() {
        if peek(155) < 3 && within(prop, "Prop Vault") { cmds(`get ${props[prop]}; hit herman with ${props[prop]}`); }
    }
    cmd("untie hildegarde");
});

solve();
