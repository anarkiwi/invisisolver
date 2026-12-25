// Planetfall

story("fb6023561fd4a15aba5d921fc9213bacc2d99c513927a96aaa96e03ea86d9ca6");
win("pc=1327e");
lose(|| holds("prompt=c084") && !won());

/// Colours of goo left in the kit.
fn goos() { ["red", "green", "brown"].filter(|colour| within(`blob of ${colour} goo`, "survival kit")) }

/// Global 188 is above zero while the player is hungry and thirsty.
fn keep_fed() {
    on("hunger", || peek(188) > 0 && carry("survival kit"), || {
        cmd("open kit");
        for colour in goos() { if peek(188) > 0 { cmd(`eat ${colour} goo`); } }
    });
    on("thirst", || peek(188) > 0 && goos().is_empty() && carry("canteen"), || cmds("open canteen; drink liquid; drop canteen"));
}

/// Wait for the elevator that a button calls or sends off.
fn elevator(door, commands) {
    cmds(commands);
    wait_until(|| opened(door));
}

fn call_upper() {
    walk("Elevator Lobby");
    elevator("blue door", "press blue button");
}

fn ride_upper(way) {
    elevator("blue door", `N; slide upper card through slot; press ${way} button`);
    cmd("S");
}

/// Global 94 is the colour of the fluid that the communications system asks for, and 10 once it works.
fn pour_fluid() {
    walk("Machine Shop");
    cmd("put flask under spout");
    cmd(`press ${["red", "blue", "green", "yellow", "gray", "brown", "black"][peek(94) - 1]} button`);
    cmd("get flask");
    call_upper();
    ride_upper("up");
    walk("Comm Room");
    cmds("pour fluid in hole; SW");
    ride_upper("down");
}

wait_until(|| flag("escape pod bulkhead", 11));
cmds("W; get in web");
wait_until(|| here("survival kit"));
cmds("get out of web; get kit; open door; out");
wait_until(|| in_room("Crag"), "U");
walk("Tool Room");
cmd("get bar");
walk("Admin Corridor South");
must("hold bar over crevice; drop bar", || carry("key"));
walk("Mess Corridor");
cmds("unlock padlock with key; remove padlock; drop padlock; drop kit; open door; N");
must("drop key; drop brush; get ladder", || carry("ladder"));
walk("Admin Corridor");
cmds("drop ladder; extend ladder; put ladder across rift; N; W; open desk");
must("get kitchen card and upper card; W; open desk; get shuttle card", || carry("shuttle access card"));
keep_fed();
walk("Mess Corridor");
cmd("get kit");
walk("Mess Hall");
cmds("get canteen; slide kitchen card through slot; S; open canteen; put canteen in niche");
cmds("press button; get canteen; close canteen; N; drop kitchen card");
walk("Robot Shop");
cmds("open floyd; get lower card; turn on floyd");
call_upper();
cmds("drop canteen; drop lower card; drop shuttle card");
ride_upper("up");
walk("Comm Room");
cmd("SW");
ride_upper("down");
walk("Tool Room");
while !(carry("glass flask") && carry("upper elevator access card")) {
    cmds("get flask; get upper card");
}
pour_fluid();
walk("Dorm C");
wait_until(|| peek(190) > 0);
wait_until(|| peek(190) == 0, "lie down; wait");
must("stand up; get all", || carry("upper elevator access card"));
wait_until(|| peek(94) == 10, || pour_fluid());
cmds("drop flask; drop upper card");
walk("Storage East");
must("get good bedistor", || carry("good ninety-ohm bedistor"));
walk("Tool Room");
cmd("get pliers");
walk("Elevator Lobby");
if goos().is_empty() || goos() == ["red"] { cmd("drop survival kit"); }
must("get shuttle card; get lower card; get canteen",
    || ["canteen", "shuttle access card", "lower elevator access card"].all(|item| carry(item)));
walk("Elevator Lobby");
elevator("red door", "press red button");
elevator("red door", "S; slide lower card through slot; press down button");
cmds("N; drop lower card");
walk("Kalamontee Platform");
// Floyd is #110.
wait_until(|| here("#110"));
cmds("S; E");
// Global 199 counts the turns of the shuttle's ride. Braking has to be on time, without a meal in between.
off("hunger");
off("thirst");
cmds("slide shuttle card through slot; press lever");
wait_until(|| peek(199) >= 11);
cmds("pull lever; pull lever");
wait_until(|| opened("#203"));
keep_fed();
cmds("W; N; drop shuttle card");
wait_until(|| here("#110"));
walk("Repair Room");
while !carry("shiny seventeen-centimeter fromitz board") {
    if here("#110") {
        cmds("tell Floyd to go north; tell Floyd to get shiny board; get shiny board");
    } else {
        cmd("wait");
    }
}
walk("Planetary Defense");
cmds("open panel; remove second board; insert shiny board in panel");
walk("Infirmary");
cmds("get bottle; open bottle; drink medicine; drop bottle");
walk("Course Control");
cmds("open cube; remove fused bedistor with pliers; drop fused bedistor; drop pliers");
cmd("insert good bedistor in cube");
walk("Lab Storage");
cmds("open lab uniform; get teleportation card and battery");
walk("Booth 3");
cmds("slide teleportation card through slot; press 2");
walk("Tool Room");
cmds("remove old battery; drop old battery; insert new battery in laser");
must("get laser", || carry("laser"));
walk("Booth 2");
must("slide teleportation card through slot; press 3", || in_room("Booth 3"));
walk("Computer Room");
wait_until(|| here("#110"));
cmd("wait");
walk("Main Lab");
cmds("open bio-lock door; SE; E");
wait_until(|| here("#110"));
cmds("look through window; wait; open door; close door; wait; open door; close door");
cmds("get miniaturization card; W; open door; W; SW; examine output; S");
cmds("slide miniaturization card through slot; type 384; E; N; N; turn dial to 1");
cmd("look into relay");
wait_until(|| !within("speck", "micro-relay"), "burn speck");
wait_until(|| peek(12) >= 10, "fire laser");
cmds("S; throw laser into void; S; W; N; open desk; get mask; wear mask");
cmds("press emergency button; open door; W; open lab door; W; W; open door; W; W; W; S; S");
cmd("press button");
wait_until(|| won(), "wait; N");
