// Deadline
//
// The case needs proof of the poison, a motive and the bond between the culprits. Every step waits
// for people who keep their own times.

story("df14b33428bff5057b6569427da5d9be3ccb92497b6d2d0ea7b1d3821739d629");
player("#160");
win("pc=152cd");
let question = "prompt=6ba2";

/// Walk through the front door, which others close.
fn go_to(place) {
    try { walk(place); } catch {
        try { walk("Foyer"); } catch { walk("Front Path"); }
        cmd("open door");
        walk(place);
    }
}

/// Walk to somebody, who may go elsewhere meanwhile.
fn find(person) { wait_until(|| here(person), || go_to(person)); }

task("pad", [], || {
    go_to("Library");
    cmds("get pad; get pencil; rub pad with pencil");
});

// McNabb comes upon the holes in his roses at about eleven and keeps grumbling about them.
task("fragment", [], || {
    go_to("Garden Path");
    wait_until(|| peek(113) != 0, "wait", question);
    find("#159");
    cmd("mcnabb, show me the holes");
    wait_until(|| in_room("Among the Roses"), "follow mcnabb");
    cmd("examine holes");
    wait_until(|| carry("fragment"), "dig around holes");
    cmd("analyze fragment for loblo");
});

// George hides the new will and opens the safe after the reading at noon, once he knows that his
// father's calendar gave the will away.
task("safe", [], || {
    go_to("Library");
    cmds("get calendar; turn page of calendar");
    go_to("Living Room");
    wait_until(|| peek(65) == 1, "wait", question);
    find("#153");
    cmd("show calendar to george");
    go_to("Library");
    cmds("open balcony door; n");
    wait_until(|| within("#153", "Hidden Closet"), "wait", question);
    wait_until(|| peek(73) >= 10, "wait 1 minute", question);
    cmds("s; examine bookshelf; push black button; examine safe; get papers; read papers");
});

// Accused with the report, Dunbar goes out to meet Baxter and drops a ticket on the way. She does
// not live much longer.
task("ticket", ["fragment", "safe"], || {
    wait_until(|| carry("lab report"), "wait", question);
    find("#155");
    cmd("show lab report to dunbar");
    // She forgets about Baxter if she is just leaving for her own reasons.
    when_lucky("accuse dunbar", || here("#155"), || { cmd("look"); find("#155"); });
    go_to("Front Path");
    wait_until(|| peek(32) == 1, "wait", question);
    cmds("get ticket; show ticket to dunbar");
});

task("arrest", ["pad", "ticket"], || cmd("arrest baxter and dunbar"));

solve();
