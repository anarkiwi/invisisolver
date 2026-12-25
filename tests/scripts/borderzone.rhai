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
cmds("take camera; drop document; take picture of document; again; rewind film; open camera; take color film; open window; throw camera through window; remove carnation; take bag; throw bag through window; take document; open door; e; s; w");
cmds("take towel; turn on water; wet towel; turn off water; drop color film; drop carnation; put document in toilet; e; n; w; clean up blood; e; s; w; put towel in toilet; flush toilet");
// A shred of the document comes back up after a while.
while !within("shred of the document", "toilet") { cmd("wait"); }
cmds("flush toilet; e; n; w");
wait_until(|| holds("prompt=b75a"));
cmd("no");
wait_until(|| within("passport", "front-facing seat"));
cmds("e; s; w; take color film; take carnation; e; s; wear carnation");
// Global 28 is the person who bumps into the player, and 57 is the contact.
wait_until(|| peek(28) == peek(57));
cmd("say \"popka izim\"");
// The contact takes the film only after the phrase, and only if nothing has raised suspicion.
must("give color film to contact", || holds(train));
cmd("continue");
cmds("tear clothes; tie scrap around wound; ne; ne; n; ne; ne");
wait_until(|| within("#239", "Outside Hut"));
cmds("open door; in; close door; take all; oil door; wear boots; wear parka");
wait_until(|| within("#239", "Living Room"));
cmds("open door; e; ne; ne; se; enter swamp; s; sw; sw; w; n; n; n; nw; w; nw");
cmds("open door; in; take binoculars; examine tools; wear gloves; take cutters; out; n; n; watch lights");
// The run across the open field is timed. The searchlights must not meet it.
let run = || { cmd("run north"); while asks_key() { tick(); } };
wait_until(|| would(run, || !over.call() && !in_room("Border Zone, Left")));
run.call();
// A guard notices each command with a chance that grows as he comes closer.
avoid(|| over.call() && !holds(border), ["wait", "look"]);
cmds("watch guards; e; examine fence; cut fence with cutters; bend fence; climb through fence; n; open pen; press button; press button; attach pen to nw post");
let escape = || {
    cmds("close pen; up; climb brace; knock on door; pull leg; climb ladder; enter tower");
    wait_until(over);
};
wait_until(|| would(escape, || holds(border)));
must(escape, || holds(border));
cmd("continue");
// Topaz follows, and shoots the sniper if something small outside shows him the door.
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
