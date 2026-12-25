// planetfall
story("fb6023561fd4a15aba5d921fc9213bacc2d99c513927a96aaa96e03ea86d9ca6");
win("pc=1327e");
lose(|| holds("prompt=c084") && !holds("pc=1327e"));
watch("pc=1327e");
let colour = "";

wait_until(|| holds("set=escape pod bulkhead,11"));
cmds("W; get in web");
wait_until(|| here("survival kit"));
cmds("get out of web; get kit; open door; out");
while !in_room("Crag") {
    cmd("U");
}
walk("Tool Room");
cmd("get bar");
walk("Admin Corridor South");
cmds("hold bar over crevice; drop bar");
if !carry("key") { throw "expected state=carry(key)"; }
walk("Mess Corridor");
cmds("unlock padlock with key; remove padlock; drop padlock; drop kit; open door; N");
cmds("drop key; drop brush; get ladder");
if !carry("ladder") { throw "expected state=carry(ladder)"; }
walk("Admin Corridor");
cmds("drop ladder; extend ladder; put ladder across rift; N; W; open desk");
cmds("get kitchen card and upper card; W; open desk; get shuttle card");
on("hunger", || peek(188) > 0 && carry("survival kit"), || {
    cmd("open kit");
    if peek(188) > 0 && holds("in=blob of red goo:survival kit") {
        cmd("eat red goo");
    }
    if peek(188) > 0 && holds("in=blob of green goo:survival kit") {
        cmd("eat green goo");
    }
    if peek(188) > 0 && holds("in=blob of brown goo:survival kit") {
        cmd("eat brown goo");
    }
});
on("thirst", || peek(188) > 0 && !holds("in=blob of red goo:survival kit") && !holds("in=blob of green goo:survival kit") && !holds("in=blob of brown goo:survival kit") && carry("canteen"), || {
    cmds("open canteen; drink liquid; drop canteen");
});
walk("Mess Corridor");
cmd("get kit");
if !carry("shuttle access card") { throw "expected state=carry(shuttle access card)"; }
walk("Mess Hall");
cmds("get canteen; slide kitchen card through slot; S; open canteen; put canteen in niche");
cmds("press button; get canteen; close canteen; N; drop kitchen card");
walk("Robot Shop");
cmds("open floyd; get lower card; turn on floyd");
walk("Elevator Lobby");
cmd("press blue button");
wait_until(|| opened("blue door"));
cmds("drop canteen; drop lower card; drop shuttle card; N; slide upper card through slot");
cmd("press up button");
wait_until(|| opened("blue door"));
cmd("S");
walk("Comm Room");
cmds("SW; N; slide upper card through slot; press down button");
wait_until(|| opened("blue door"));
cmd("S");
walk("Tool Room");
while !(carry("glass flask") && carry("upper elevator access card")) {
    cmds("get flask; get upper card");
}
walk("Machine Shop");
cmd("put flask under spout");
colour = #{"1": "red", "2": "blue", "3": "green", "4": "yellow", "5": "gray", "6": "brown", "7": "black"}[peek(94).to_string()];
cmd(`press ${colour} button`);
cmd("get flask");
walk("Elevator Lobby");
cmd("press blue button");
wait_until(|| opened("blue door"));
cmds("N; slide upper card through slot; press up button");
wait_until(|| opened("blue door"));
cmd("S");
walk("Comm Room");
cmds("pour fluid in hole; SW; N; slide upper card through slot; press down button");
wait_until(|| opened("blue door"));
cmd("S");
walk("Dorm C");
wait_until(|| peek(190) > 0);
while !(peek(190) == 0) {
    cmds("lie down; wait");
}
cmds("stand up; get all");
if !carry("upper elevator access card") { throw "expected state=carry(upper elevator access card)"; }
while !(peek(94) == 10) {
    walk("Machine Shop");
    cmd("put flask under spout");
    colour = #{"1": "red", "2": "blue", "3": "green", "4": "yellow", "5": "gray", "6": "brown", "7": "black"}[peek(94).to_string()];
    cmd(`press ${colour} button`);
    cmd("get flask");
    walk("Elevator Lobby");
    cmd("press blue button");
    wait_until(|| opened("blue door"));
    cmds("N; slide upper card through slot; press up button");
    wait_until(|| opened("blue door"));
    cmd("S");
    walk("Comm Room");
    cmds("pour fluid in hole; SW; N; slide upper card through slot; press down button");
    wait_until(|| opened("blue door"));
    cmd("S");
}
cmds("drop flask; drop upper card");
walk("Storage East");
cmd("get good bedistor");
if !carry("good ninety-ohm bedistor") { throw "expected state=carry(good ninety-ohm bedistor)"; }
walk("Tool Room");
cmd("get pliers");
walk("Elevator Lobby");
if !holds("in=blob of green goo:survival kit") && !holds("in=blob of brown goo:survival kit") {
    cmd("drop survival kit");
}
cmds("get shuttle card; get lower card; get canteen");
if !(carry("canteen") && carry("shuttle access card") && carry("lower elevator access card")) { throw "expected {'all': ['state=carry(canteen)', 'state=carry(shuttle access card)', 'state=carry(lower elevator access card)']}"; }
walk("Elevator Lobby");
cmd("press red button");
wait_until(|| opened("red door"));
cmds("S; slide lower card through slot; press down button");
wait_until(|| opened("red door"));
cmds("N; drop lower card");
walk("Kalamontee Platform");
wait_until(|| here("#110"));
cmds("S; E");
off("hunger");
off("thirst");
cmds("slide shuttle card through slot; press lever");
wait_until(|| peek(199) >= 11);
cmds("pull lever; pull lever");
wait_until(|| opened("#203"));
on("hunger", || peek(188) > 0 && carry("survival kit"), || {
    cmd("open kit");
    if peek(188) > 0 && holds("in=blob of red goo:survival kit") {
        cmd("eat red goo");
    }
    if peek(188) > 0 && holds("in=blob of green goo:survival kit") {
        cmd("eat green goo");
    }
    if peek(188) > 0 && holds("in=blob of brown goo:survival kit") {
        cmd("eat brown goo");
    }
});
on("thirst", || peek(188) > 0 && !holds("in=blob of red goo:survival kit") && !holds("in=blob of green goo:survival kit") && !holds("in=blob of brown goo:survival kit") && carry("canteen"), || {
    cmds("open canteen; drink liquid; drop canteen");
});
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
cmds("remove old battery; drop old battery; insert new battery in laser; get laser");
if !carry("laser") { throw "expected state=carry(laser)"; }
walk("Booth 2");
cmds("slide teleportation card through slot; press 3");
if !in_room("Booth 3") { throw "expected room=Booth 3"; }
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
while holds("in=speck:micro-relay") {
    cmd("burn speck");
}
while !(peek(12) >= 10) {
    cmd("fire laser");
}
cmds("S; throw laser into void; S; W; N; open desk; get mask; wear mask");
cmds("press emergency button; open door; W; open lab door; W; W; open door; W; W; W; S; S");
cmd("press button");
while !holds("pc=1327e") {
    cmds("wait; N");
}
