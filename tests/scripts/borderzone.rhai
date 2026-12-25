// Border Zone
//
// Each chapter that is won offers the next one, so a single session plays all three.
// Each ending that congratulates the player is checked where it happens.
story("58bee822373119873a42d4a074ebbf495c4834365c27b0426561324ec505897e");
let train = "pc=1bb57";
let border = "pc=12940";
watch(train);
watch(border);
win("pc=2059f");
player("#305");

// b86a asks what to do after the end of a chapter, and b75a is a yes or no question.
let over = || holds("prompt=b86a");

key("1");

// Chapter 1. The man in the trench coat comes along the passageway and asks about the agent at about
// 17:36. Until then he notices a document, film or camera that is carried past him. He must not see
// the blood, the document, the camera or a carnation that is worn. The guards search the compartment
// at the border, but not the lavatory.
task("photograph", [], || {
    walk("Your Compartment");
    cmds("take camera; drop document; take picture of document; again; rewind film; open camera");
    cmds("take color film; drop color film; drop camera");
});
// The camera lies in the bag at first.
task("camera", ["photograph"], || {
    walk("Your Compartment");
    cmds("open window; take camera; throw camera through window; take bag; throw bag through window");
});
// A shred of the document comes back up after a while.
task("document", ["photograph"], || {
    walk("Your Compartment");
    cmd("take document");
    walk("Lavatory");
    cmds("put document in toilet; flush toilet");
    wait_until(|| within("shred of the document", "toilet"));
    cmd("flush toilet");
});
task("blood", ["document"], || {
    walk("Lavatory");
    cmds("take towel; turn on water; wet towel; turn off water");
    walk("Your Compartment");
    cmd("clean up blood");
    walk("Lavatory");
    cmds("put towel in toilet; flush toilet");
});
task("carnation", [], || cmd("remove carnation"));
task("question", ["blood", "carnation"], || {
    walk("Your Compartment");
    wait_until(|| holds("prompt=b75a"));
    cmd("no");
});
task("film", ["question"], || {
    walk("Your Compartment");
    cmd("take color film");
    walk("Lavatory");
    cmd("drop color film");
});
task("contact", ["camera", "film"], || {
    walk("Your Compartment");
    cmd("drop carnation");
    wait_until(|| within("passport", "front-facing seat"));
    cmd("take carnation");
    walk("Lavatory");
    cmds("take color film; e; s; wear carnation");
    // Global 28 is the person who bumps into the player, and 57 is the contact.
    wait_until(|| peek(28) == peek(57));
    cmd("say \"popka izim\"");
    // The contact takes the film only after the phrase, and only if nothing has raised suspicion.
    must("give color film to contact", || holds(train));
    cmd("continue");
});

solve();

// Chapter 2.
// The wound slows the player down, who then reaches the hut together with the guards.
task("wound", [], || cmds("tear clothes; tie scrap around wound"));
task("hut", ["wound"], || {
    walk("Behind Hut");
    wait_until(|| within("#239", "Outside Hut"));
    cmds("open door; in; close door; take oil; oil door; drop oil; wear boots; wear parka");
    wait_until(|| within("#239", "Living Room"));
    cmds("open door; e; ne; ne; se; enter swamp; s; sw; sw; w");
});
task("shed", ["wound"], || {
    walk("Outside Shed");
    cmds("open door; in; examine tools; wear gloves; take cutters; out");
});
// Two clicks of the pen's button set two minutes.
task("pen", [], || cmds("open pen; press button; press button"));
task("border", ["hut", "shed", "pen"], || {
    walk("Border Zone, Left");
    cmd("watch lights");
    // The run across the open field is timed. The searchlights must not meet it.
    let run = || { cmd("run north"); while asks_key() { tick(); } };
    when_lucky(run, || !over.call() && !in_room("Border Zone, Left"), "wait; look");
    // A guard notices each command with a chance that grows as he comes closer.
    avoid(|| over.call() && !holds(border), ["wait", "look"]);
    cmds("watch guards; e; examine fence; cut fence with cutters; bend fence; climb through fence; n");
    cmd("attach pen to nw post");
    let escape = || {
        cmds("close pen; up; climb brace; knock on door; pull leg; climb ladder; enter tower");
        wait_until(over);
    };
    when_lucky(escape, || holds(border), "wait");
    cmd("continue");
});

solve();

// Chapter 3. Topaz follows, and shoots the sniper if something small outside shows him the door.
// Globals 108 and 199 are the sniper's floor and hallway, and 103 picks his password.
walk("Sidewalk Cafe");
cmd("call topaz");
walk("Street Vendor");
cmds("topple cart; w; take can; put can under ladder; stand on can");
for floor in 0..peek(108) { cmd("up"); }
cmds("open window; n");
walk("#" + peek(199));
cmds("drop matchbook; knock on eastern door");
cmd("say \"" + ["besnap", "riznik", "belboz", "brzni"][peek(103) - 1] + "\"");
cmd("hide behind door");
wait_until(|| within("#198", "Sniper's Room"));
cmd("hit topaz");
