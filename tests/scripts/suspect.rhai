// Suspect
//
// The detective comes at half past ten and arrests the right pair once he has every piece of
// evidence. The others act by the clock until then.

story("cdfc32fc1512f2fa89410656d7015204e94efff8aeda93a0c60cbda6eedfc30b");
player("#99");
win("pc=1a11e");
lose(|| holds("pc=178ea"));
watch("pc=178ea");
let question = "prompt=7f2c";

/// Say something to the detective, #50. A global is 1 once he has taken it in.
fn convince(command, known) {
    wait_until(|| peek(known) == 1, || { walk("#50"); cmd(command); });
}

fn show(object, known) {
    if peek(known) == 0 && !carry(object) && !within(object, "fairy mask") { throw "no " + object; }
    convince("show " + object + " to detective", known);
}

/// Go to the office, whose doors open for the player.
fn office() { walk("Hall at Office"); cmd("n"); }

walk("Long Hall South");
wait_until(|| in_room("Long Hall Begins"), "s");

// Alicia, #80, rings at quarter past nine in a dry spell, but her overcoat is wet.
task("alicia", [], || {
    walk("Entry Hall");
    wait_until(|| within("#80", "Front Porch"), "wait 1 minute", question);
    cmds("open front door; examine weather");
});

task("office", ["alicia"], || {
    office();
    cmds("drop notebook; drop pen; examine basket; take business card; take manila folder; take fairy mask; look into fairy mask");
});

// Marston throws the paper into the fire shortly after the detective arrives.
task("paper", ["office"], || {
    walk("Near Fireplace");
    wait_until(|| within("sheet of paper", "fieldstone fireplace"), "wait 1 minute", question);
    cmds("take paper; read paper");
});

// The detective looks round the house and arrests the player before half past eleven, unless five
// things point elsewhere, global 21. He finds two of them himself.
let office_evidence = || {
    show("business card", 28);
    show("manila folder", 27);
    show("dark hair", 29);
};
upkeep("suspicion", || peek(21) < 5 && clock() >= 23 * 60, office_evidence);

task("investors", ["paper"], || show("sheet of paper", 25));

// Michael hid the trust folder in his car before the detective came.
task("trust", ["paper"], || {
    office();
    cmds("n; w; open tool chest; take crowbar; open bmw's trunk with crowbar; take trust folder");
    show("trust folder", 26);
});

task("overcoat", ["paper"], || {
    fetch("wet overcoat", "wet overcoat");
    show("wet overcoat", 31);
});
task("weather", ["paper"], || convince("tell detective about weather", 22));

// Smythe threw the broken glass into the kitchen trash.
task("glass", ["paper"], || {
    fetch("trash basket", "basket");
    convince("detective, fingerprint glass", 30);
});

task("arrest", ["investors", "trust", "overcoat", "weather", "glass"], || {
    office_evidence.call();
    wait_until(|| here("#50"), || walk("#50"));
    cmd("detective, arrest michael and alicia");
});

solve();
