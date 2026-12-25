// spellbreaker
story("e274e4ea6da1224eeb1ad2050bf55c3998426b4de49daa2d04f0fccbd9f987ae");
win("pc=92fe");
// The dead are sent to the boneyard.
lose(|| holds("prompt=b4bd") && !holds("pc=92fe") || in_room("Boneyard"));
fn fatal(command) { predict(|| { cmd(command); true }) != true }
watch("pc=92fe");

// Magic fails at random, so a spell is learned and cast until it has worked.
fn learn(spell, copies) {
    while prop(spell + " spell", 27) < copies { cmd("learn " + spell); }
}
fn learn(spell) { learn(spell, 1); }
fn attempt(spell, target) {
    learn(spell);
    cmd(spell + " " + target);
}
fn cast(spell, target, worked) {
    while !worked.call() { attempt(spell, target); }
}
// Cubes in the order they are found, which is the number written on each.
fn cube(n) {
    ["#238", "#100", "#169", "#235", "#85", "#134", "#44", "#222", "#86", "#215", "#92", "#224"][n - 1]
}
fn hold(n) { while !carry(cube(n)) { cmd("get " + n + " from zipper"); } }
// A cube takes the player to its own room.
fn enter(n, place) {
    hold(n);
    cast("blorple", "" + n, || in_room(place));
    rest();
}
fn inscribe(spell) { while !within(spell + " spell", "spell book") { cmd("gnusto " + spell); } }
// Fatigue makes learning fail.
fn rest() { while peek(15) >= 0 { cmd("sleep"); } }

// The guildmasters turn into newts and the shadowy figure leaves by the south door.
cmds("z; z; z; z; s; get bread; s");
cast("lesoch", "", || holds("set=cloud of orange smoke,12"));
cmds("get cube; write 1 on cube");
enter(1, "Packed Earth");
while !holds("set=magic burin,8") { cmd("frotz burin"); }
// The way down leads into the air, where a roc usually catches the falling. With the ground close, go back and try again.
while !in_room("In Roc Nest") {
    if in_room("Packed Earth") {
        learn("blorple");
        cmd("d");
    } else if in_room("Midair") && peek(117) in 1..3 {
        cmd("blorple 1");
    } else {
        cmd("z");
    }
}
cmds("get stained scroll");
inscribe("caskly");

enter(1, "Packed Earth");
cmds("e; s; get zipper; open zipper; reach in zipper; look in zipper; get flimsy scroll");
enter(1, "Packed Earth");
cmds("s; get dirty scroll");
inscribe("throck");
cmds("u");
// Time has to stop with the avalanche overhead.
while !fatal("z") { cmd("z"); }
cmds("cast girgol; u; u; u; u; get coin; w");
while !carry("#100") {
    attempt("caskly", "hut");
    cmd("get cube");
}
cmds("write 2 on cube; e; put coin in zipper; put bread in zipper; put knife in zipper");
enter(2, "Soft Room");
cmd("s");
while !carry("weed") { cmd("pull weed"); }

enter(1, "Packed Earth");
cmds("w; n");
cmd("plant weed");
// The grown weed gives the ogre a sneezing fit.
while !would("d", || in_room("Ogre Lair")) { attempt("throck", "weed"); }
cmds("d; get dusty scroll; get gold box; u; s");
inscribe("espnis");
cmds("open box; get cube; put box in zipper; write 3 on cube");
enter(3, "Water Room");
cmds("get bread from zipper");
learn("blorple");
cmds("drop all except bread; s; drop bread; get cube; get bottle");
enter(3, "Water Room");
cmds("get spell book; open bottle; get damp scroll");
inscribe("liskon");
cmds("get all; n");
rest();
cast("liskon", "me", || peek(78) == 1);
while !holds("set=bottle,8") { cmd("frotz bottle"); }
learn("blorple");
cmds("drop all except bottle; get 3; enter outflow pipe; w; get cube; w; climb out of pipe; blorple 3; n; get all; write 4 on cube; put bottle in zipper");
enter(1, "Packed Earth");
cmds("e; n");
// The shrunken serpent leaves the way north open.
while !would("n", || in_room("North of Serpent")) { attempt("liskon", "serpent"); }
cmds("n; n");

// The idol lives for a few turns. The jaw stays open if it turns back to stone in the middle of a yawn.
fn alive() { holds("set=rodent idol,31") }
fn doze() {
    cmd("espnis idol");
    while alive() { cmd("z"); }
}
while peek(122) == 0 || alive() {
    if !alive() {
        rest();
        learn("espnis");
        attempt("malyon", "idol");
    } else if would(doze, || peek(122) == 1) {
        doze();
    } else {
        cmd("z");
    }
}
cmds("climb idol; get cube; d; write 5 on cube");
enter(5, "Air Room");
cmds("n; get white scroll");
enter(5, "Air Room");
inscribe("tinsot");
cmds("w; e; examine blue carpet; get coin from zipper; point at blue carpet; buy blue carpet; offer 300; offer 400; offer 500");
// The merchant hands over the wrong carpet.
cmds("get blue carpet; w");
enter(3, "Water Room");
cmds("n");
while !opened("trap door") { cmd("rezrov trap door"); }

// Two layers of ice block the drain, the chamber fills, and a floe carries the player up to the trap door.
// The water ruins an unprotected book, so both castings must work without another look at it.
let flood = || cmds("put spell book in zipper; put blue carpet in zipper; close zipper; tinsot channel; tinsot water");
loop {
    while peek(44) < 1 { attempt("tinsot", "channel"); }
    learn("tinsot", 2);
    if would(flood, || here("ice floe")) { break; }
    cmd("tinsot zipper");
}
flood.call();
cmd("stand on ice floe");
wait_until(|| peek(119) == 4);
cmds("u; get cube; open zipper; write 6 on cube; put all in zipper; get spell book; e; n");
while !opened("#107") { cmd("rezrov cabinet"); }
cmds("get moldy book");
cast("caskly", "moldy book", || holds("clear=moldy book,6"));
cmds("read moldy book");
inscribe("snavig");
cmds("s; w; u; get blue carpet; drop blue carpet; sit on blue carpet; u; w; w; w; w; d; get off carpet; get cube");
cmds("sit on blue carpet; u; e; e; e; e; d; get off carpet; get blue carpet; d; get magic burin from zipper; write 7 on cube");
enter(3, "Water Room");
// The spell cannot be learned again under water. Cubes in hand make magic more reliable.
cmds("drop magic burin; put blue carpet in zipper");
for n in [1, 2, 4, 5, 6, 7] { hold(n); }
let dive = || {
    cmds("put spell book in zipper; close zipper; drop zipper; s; get 3; snavig grouper; d");
    for i in 0..8 { if peek(177) == 161 { cmd("z"); } }
    cmds("get all; get cube; u");
};
loop {
    rest();
    learn("blorple", 2);
    learn("snavig");
    if would(dive, || carry(cube(3)) && carry(cube(8))) { break; }
    cmd("snavig zipper");
}
dive.call();
enter(3, "Water Room");
cmds("get zipper; open zipper; put all in zipper; get magic burin; get spell book; get cube; write 8 on cube; n");

enter(8, "Light Room");
cmds("w");
wait_until(|| here("lava fragment"));
cast("tinsot", "fragment", || holds("clear=lava fragment,6"));
cmds("get fragment; put fragment in zipper");
enter(4, "Changing Room");
cmds("n; get compass rose");
enter(4, "Changing Room");
cmds("w; put compass rose in carving; get compass rose; n; touch nw rune with rose; nw; touch w rune with rose; w; touch ne rune with rose; ne");
while !would("w", || in_room("#119")) { cmd("rezrov alabaster"); }
cmds("w; get cube; write 9 on cube");
enter(9, "No Place");
cmds("s; get fragment from zipper; give fragment to green rock; sit on green rock");

// The green rock carries the player over a grid while the brown rock slides away from it.
// Grid positions count four to a row.
fn apart() {
    let rows = (peek(73) / 4 - peek(212) / 4).abs();
    let columns = (peek(73) % 4 - peek(212) % 4).abs();
    if rows > columns { rows } else { columns }
}
let rides = ["n", "ne", "e", "se", "s", "sw", "w", "nw"].map(|way| "rock, " + way);
let cornered = || rides.some(|ride| would(ride, || apart() == 0));
while apart() > 0 {
    let gap = apart();
    choose(rides, || apart() == 0)
        || choose(rides, cornered)
        || choose(rides, || apart() < gap)
        || choose(rides, || apart() == gap)
        || act(rides[0]);
}
cmds("jump to brown rock; get cube; write 10 on cube");
enter(10, "Dark Room");
cmd("d");

// A visitor among the grues has to look like one until the way back up is reached.
let visit = || {
    cmds("drop spell book; d; snavig grue; d; climb pillar; get cube; d; u; u");
    while peek(177) != 0 { cmd("z"); }
};
cmds("put all in zipper; get spell book; get magic burin; drop magic burin; close zipper; drop zipper");
loop {
    rest();
    learn("snavig");
    if would(visit, || carry(cube(11)) && in_room("Dark Cave")) { break; }
    cmd("snavig zipper");
}
visit.call();
cmds("get all; open zipper; write 11 on cube");
enter(11, "Fire Room");

// The way that is closed in a cube's own room leads to the gold box if that cube was the last in it.
cmds("n; get gold box from zipper; get 10 from zipper; put 10 in gold box; get 10; throw gold box at outcropping");
enter(10, "Dark Room");
cmds("u; get gold box; get cube; write 12 on cube; put all in zipper; get spell book");
enter(7, "String Room");
cmds("s; ask belboz about me");
// Which question Belboz asks.
cmd(["barsap", "barbel", "gustar", "dimithio", "forburn", "berknip"][peek(137) - 1]);
cmds("ask belboz about cube; ask belboz about figure; look");
enter(9, "No Place");
cmds("e");
while !would("n", || in_room("Outer Vault")) { cmd("rezrov door"); }
learn("blorple", 2);
learn("jindak");
cmds("put all in zipper; get spell book; n; jindak");
// One cube of the twelve is real, and only leads out once the piles have been tested.
let real = 1;
while !would("get x" + real + "; blorple x" + real, || in_room("Sand Room")) { real += 1; }
cmds("get x" + real + "; blorple x" + real + "; d; get key from zipper; unlock cabinet with key; open cabinet; get vellum scroll");
learn("blorple", 3);
cmds("put spell book in cabinet; close cabinet; lock cabinet with key; rezrov door; blorple x" + real);
// The sack in the flooding ruins takes the place of the zipper, which has to be left as it will be found.
cmds("u; open sack; get flimsy scroll; get magic burin from zipper; copy flimsy scroll to vellum scroll; get sack; empty zipper into sack; put flimsy scroll in zipper; close zipper; drop zipper; get 12; blorple 12");
cmds("e; z; z; z; get knife; z; z; z; z; z; z");
// Something else must take the place of the magic cube while time stands still.
cmds("cast girgol; get 12; put sack in tesseract");
