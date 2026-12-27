// Ballyhoo
//
// Every task leaves what it finds beside the big top and sets off with what it needs.

story("05e6558febc163cb6e6ea6fb0d2af3a9238fe8cb1360a9245c3e81ff01da0b44");
player("#211");
win("pc=16850");
// Global 1 is the score.
win("global:1=200");
lose(|| holds("prompt=b0d9") && !won());

// The blackjack dealer asks about another card.
on("card", || holds("prompt=82ac"), || cmd("n"));

/// Set off with a few things, each an object and its word.
fn trip(items, body) {
    walk("Beside the Big Top");
    cmd("drop all");
    fetch_all(items);
    body.call();
}

const TICKET = ["your ticket", "ticket"];

/// The turnstile wants a ticket. The hole that the elephant breaks in the fence does not.
fn enter() {
    if holder("elephant") == "" {
        walk("Near White Wagon");
        cmds("ne; n");
    } else {
        walk("Connection");
        cmds("put ticket in slot; e");
    }
}

fn midway(items, body) {
    trip(if holder("elephant") == "" { items } else { items + [["your ticket", "ticket"]] }, || {
        enter();
        body.call();
    });
}

/// Through the pleats at the back of the prop tent.
fn camp(items, body) {
    trip(items, || {
        walk("Inside Prop Tent");
        cmd("s");
        body.call();
    });
}

const POLE = ["fiberglass pole", "pole"];
const KEY = ["skeleton key", "key"];
const BUCKET = ["bucket", "bucket"];

// Comrade Thumb soon gets down from the fountain by himself, and then he is no friend among the clowns.
task("midget", [], || {
    walk("Connection");
    cmd("help midget");
});

// Until the two have talked in the tent nobody finds the way under the bleachers.
task("conversation", ["midget"], || trip([], || {
    walk("Inside Prop Tent");
    cmds("hide behind president; listen to conversation; again");
}));

task("ticket", ["conversation"], || trip([], || {
    walk("In the Wings");
    cmd("ne");
    cmds("search garbage; take ticket; punch out blue dot");
}));

// The pole keeps the balance on the tightrope. The guard lets in who sounds like Comrade Thumb.
task("clowns", ["conversation"], || trip([["clown mask", "mask"], POLE], || {
    walk("Performance Ring");
    cmds("drop mask; u; e; e; e; e; e; e; take balloon; w; w; w; w; w; w; d; d; take all");
    walk("Back Yard");
    cmds("untie balloon; inhale helium; guard, hello; s; w; wear clown mask; knock on door; s");
    cmds("take ash tray; close door; search ash; take scrap; search tray; go under wall");
}));

task("key", ["ticket"], || midway([POLE], || {
    cmds("ask pitchman about dr nostrum; s; se; look into cage; take keys with pole; unlock door; open door");
    cmds("n; take bucket; take meat; s");
}));

task("whip", ["clowns", "key"], || camp([KEY], || {
    walk("Camp, East");
    cmds("unlock compartment; open compartment; take whip; n");
}));

task("stool", ["ticket"], || midway([], || {
    fetch("stool");
    cmds("nw; s");
}));

// The whip and the stool keep the lions off, and the meat draws them out.
task("case", ["whip", "stool"], || trip([KEY, ["corpuscular lump of meat", "meat"], ["rawhide bullwhip", "whip"], ["stool", "stool"]], || {
    walk("Performance Ring");
    cmds("unlock cage; open cage; w; whip smooth lion; again; again; lift grate; throw meat in passage");
    cmds("e; w; lower grate; search stand; e");
}));

// Harry knows whose cigarette case it is.
task("jenny", ["case"], || midway([["cigarette case", "case"]], || {
    walk("Back Yard");
    cmd("give case to harry");
    enter();
    walk("Jennifer's Boudoir");
    cmds("show case to jenny; give case to jenny");
}));

const RADIO = ["transistor radio", "radio"];

// Getting candy in the dream drops a granola bar under the grandstand of the waking world.
task("dream", ["ticket"], || midway([TICKET], || {
    walk("Hypnotist's Parlor");
    cmds("give ticket to rimshaw; rimshaw, hypnotise me; wait; wait; wait; wait; buy candy from hawker");
    cmds("give money to hawker; stand; e; u; e; d; e; u; e; d; s; stand in line; wait; wait");
    cmds("get out of long line; stand in short line; wait; wait; wait; get out of long line; yes");
    cmds("stand in long line; bite banana; drop banana; n; ask hawker about candy; u; w; d; w; u");
    cmds("w; d; w; stand");
}));

task("radio", ["dream"], || midway([], || {
    cmds("go under wall; search garbage; take bar; s; e; e; n; ne; show bar to tina; tina, hello");
    cmds("shake hands; nw; take radio; s");
}));

// The radio only gets the classical station up on the tent.
task("tape", ["radio", "key"], || midway([RADIO], || {
    fetch("pair of headphones", "headphones");
    cmds("s; drop ticket; u; u; set radio to 1170; turn radio off; rewind tape; wait; play tape; wait; wait; rewind tape");
    cmds("turn radio on; record; wait; wait; wait; wait; d; d; rewind tape; turn radio off; get ticket");
}));

// The music calms the ape.
task("ribbon", ["tape"], || midway([RADIO, KEY, ["pair of headphones", "headphones"]], || {
    walk("Menagerie");
    cmds("unlock cage; open cage; w; play tape; search straw; open trap door; take ribbon; e; close cage");
}));

// A mouse makes the elephant break the fence. The mousetrap only shows on the way under the tent wall
// from the clowns.
task("elephant", ["key", "clowns"], || trip([BUCKET, POLE, TICKET], || {
    walk("Inside Prop Tent");
    cmds("touch wood with pole; take mousetrap; drop trap; e; wait; w; e; w; catch mouse with bucket; take mouse");
    enter();
    cmds("s; show mouse to elephant; again; wait");
}));

task("spreadsheet", ["elephant"], || trip([], || {
    walk("Near White Wagon");
    cmds("u; turn crank; look into wagon; knock on door; in; lock door; search desk; take spreadsheet");
    cmds("move desk; u; read spreadsheet; d; w; ask harry about eddie smaldone");
}));

// Behind the panel the dealers have the girl in a suitcase. They keep the ticket.
task("suitcase", ["elephant", "dream"], || midway([TICKET], || {
    walk("Menagerie Nook");
    cmds("slide ticket under front; e; take ticket");
    // Global 6 is whether Comrade Thumb has helped at the blackjack table.
    wait_until(|| peek(6) == 1, "open secret panel");
    cmds("open secret panel; w");
    walk("Connection");
    enter();
    walk("Menagerie Nook");
    cmds("slide ticket under front; e; look under table; take suitcase; wait; w; u; u; wait; e; wait");
    cmds("take shaft; pull shaft; d; d");
}));

// Once the clowns are seen, the detective is knocked out when the ape is calm or the fight on the tent
// is over.
task("detective", ["clowns", "ribbon"], || midway([BUCKET], || {
    walk("Connection");
    cmd("fill bucket with water");
    enter();
    cmds("pour water on detective; ask detective about chelsea; take note and card; read note");
}));

task("dress", ["jenny"], || midway([], || {
    walk("Wardrobe Closet");
    cmd("take all");
}));

// Only the bearded lady of the troupe gets into the trailer, and only when Chuckles has fled from
// the evidence. The rescue on the tightrope follows.
task("trailer", ["dress", "spreadsheet", "suitcase", "detective"], || camp([RADIO, POLE,
    ["ribbon", "ribbon"], ["scrap of newsprint", "scrap"], ["ransom note", "note"], ["trade card", "card"],
    ["spreadsheet", "spreadsheet"], ["dress-suit combination", "dress"], ["shawl-jacket combo", "jacket"]], || {
    cmds("e; show ribbon to chuckles; show scrap to chuckles; show note to chuckles; show spreadsheet to chuckles");
    cmds("eddie,hello; show card to chuckles; search pocket; take veil; wear veil; wear dress; wear jacket; knock on door; e");
    cmds("close door; take crowbar; move moose; open door; w; w; open door with crowbar; s; take thumb");
    cmds("n; e; e; put thumb in hole; wait; take chelsea; w; n; e; ne; n; w; n; n; clap");
    cmds("roustabout, get net; take off veil; take off jacket; take off dress; drop all; w; take stand");
    cmds("e; drop stand; take radio; climb stand; u; turn radio on; drop radio; d; take pole; climb stand");
    cmds("u; u; take radio; e; e; e; w; w; w; w; drop radio and pole; d; s; s; s; e; call WPDL; w; n; n");
    cmds("n; climb stand; u; take all; e; e; e; e; e; wait; wait; wait");
}));

solve();
