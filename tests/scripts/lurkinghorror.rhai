// lurkinghorror
story("79f06726be1683509501ec0d31415baa9789b2ff2a4c9993659de2bc21e6bfd7");
win("pc=18c59");
lose(|| holds("prompt=82af") && !holds("pc=18c59"));
watch("pc=18c59");

cmds("turn on pc; login 872325412; password uhlersoth; click menu with mouse; click on paper");
cmds("read page; click on more; again; again; again");
cmds("d; z; get stone");
while !in_room("Terminal Room") { cmd("wait"); }
cmds("stand; s; w; open fridge; get coke and carton; open carton; open oven; put carton in oven; close oven");
cmds("press 4; press 0; press 5; press med; press start; wait; wait; wait; wait; open oven; get carton; e; n");
cmds("give carton to hacker; ask hacker about keys; ask hacker for master key");
cmds("s; press down button");
wait_until(|| opened("#115"));
cmds("s; open panel; get flashlight; open door; n");
walk("Temporary Basement");
cmds("get gloves and crowbar; wear gloves; u; turn on flashlight; get flask; d; turn off flashlight");
walk("#218");
cmd("get container");
// The floor waxer patrols the corridor and blocks whoever shares a stretch with it.
fn along(direction, place) {
    while !in_room(place) { cmd(if here("#235") { "wait" } else { direction }); }
}
along("e", "#210");
cmds("u; climb rope; lower ladder; open door; out; u; remove plug; drop plug; get paper; d; in; d; d; e");
cmds("smash cabinet; get axe; w; throw axe at cord; open container; pour wax on floor");
cmds("drop container and assignment");
cmds("get axe; e; e; n; d; se; get boots; wear them; u; u; unlock door with master key; open door; out; u; d; throw stone at creature; u; examine tree; dig in tub; get hand");
cmds("d; in; d; s; get stone; n; d; nw; u; s");
walk("Aero Basement");
cmds("get in forklift; start it; e; e; e; turn on flashlight; remove junk with forklift; again; again; again; e; get out of forklift");
cmds("open manhole with crowbar; d; n; d; get knife; u; s; u; w; w; turn off flashlight");
walk("#206");
cmds("s; knock on door; z; give paper to professor; s; z; z; cut line with knife; get out of pentagram; move bench; open trapdoor; d; open trapdoor");
cmds("turn on flashlight; u; put hand in liquid; z; z; get hand; get hyrax; put it on hand; drink coke");
cmds("n; open door; n; turn off flashlight; n");
// The urchin drops the bolt cutter when he sees the living hand.
while within("bolt cutter", "urchin") {
    // The way south from the corridor is a conditional exit that walk avoids.
    if (within("urchin", "Chemistry Building") || within("urchin", "Department of Alchemy"))
        && !in_room("Chemistry Building") && !in_room("Department of Alchemy") {
        walk("#206");
        cmd("s");
    }
    if in_room("Chemistry Building") && within("urchin", "Department of Alchemy") { cmd("s"); } else { walk("urchin"); }
    if here("urchin") { cmd("show hand to urchin"); }
}
fetch("bolt cutter", "cutter");
// The doors cannot be forced while the elevator moves.
fn pry() { while carry("fire axe") { cmd("wedge doors with axe"); } }

walk("Subbasement");
cmds("drop cutter, flask and axe; nw; unlock padlock with master key; get padlock; open hatch; turn on flashlight; d; e; turn valve with crowbar; z; z; z; turn valve; close valve; e; e");
cmds("remove brick with crowbar; remove new brick with crowbar; w; w; w; u; turn off flashlight; drop knife and crowbar; se; get all; u; e; e; u; press down button; d");
cmds("z; z");
pry();
cmds("d; get chain; tie chain to rod; lock it with padlock; u; put chain on hook; get axe; u; u; press up button; d; d; z; z; z");
pry();
cmds("d; get axe; turn on flashlight; n");
cmds("w; w; w; w; w; d; d; cut growth with cutter; d; n; d; s; s; d; open flask; look in it; pour liquid on slime; unlock door with master key; open door; s");
cmds("reach into pool; pull line; cut line with axe; again; again; get line; open metal cover; unplug coaxial cable; put line in socket; z; throw stone at thing; get stone");
