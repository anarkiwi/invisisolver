// hollywoodhijinx
story("39845a4c71ed6fd97be3fec337bc49545c8ac7ddd33547128a94bc53ae6c958f");
win("pc=15994");
lose(|| holds("prompt=99b2") && !holds("pc=15994"));
watch("pc=15994");

cmds("turn statue west; turn statue east; turn statue north");
cmds("n; open mailbox; get piece of paper and business card; open door; n; turn on flashlight; n");
cmds("examine model; press green; press green; press green; press black; press black; press white");
cmds("press white; press green; press green; press green; press black; press blue; press green");
cmds("press green; press green; press red; press red; press red; get ring; e; e; s");
cmds("get film and slide; examine film projector; remove cap; drop it; turn on slide projector");
cmds("insert slide in it; focus slide lens; insert film in film projector; turn on film projector");
cmds("examine screen; n; get yellow card; w; w; s; w; examine red statuette; examine white  statuette");
cmds("examine blue statuette; e; e; look behind painting; get green card; examine safe");
cmds("turn dial right 3; turn it left 7; turn it right 5; open safe; get grater; e");
// The film names the song that opens the trapdoor.
let songs = ["Yesterday", "Greensleeves", "Camelot", "Stardust", "Misty", "People", "Feelings", "Tomorrow", "Tonight", "Oklahoma"];
cmd("play " + songs[peek(100)]);
cmds("push piano north; d; s; get pillar; drop it; n; u; push piano south; again; d; n; get meter; s");
cmds("u; open piano; get violet card; w; w; drop ring; drop grater; drop meter; n; unlock door");
cmds("open it; n; get orange card; s; s; open closet; in; pull third peg; open door; out; turn newel");
cmds("w; s; look under mat; get red card; n; e; e; get sack; open window; open sack");
cmds("w; d; drop sack; w; in; remove brick; drop it; get indigo card; drop all but flashlight; u");
cmds("u; u; e; d; get penguin; u; w; d; d; d; take all; out; n; w; d; read business card; drop it; open closet door; s; get blue card; n");
cmds("examine computer; turn it on; insert red card in slot; insert orange card in slot");
cmds("insert yellow card in slot; insert green card in slot; insert blue card in slot");
cmds("insert indigo card in slot; insert violet card in slot; examine lights; u; get matchbox; e");
cmds("get paper; put it on yellowed paper; s; get red statuette; dial 576-3190; e; n; w; w; d");
cmds("take toupee; u; e; e; s; u; in; get skis; pull second peg; open door; out; n; w; w; d; u; e; e");
cmds("s; drop toupee; drop photo; drop letter; get finch; drop finch; n; n; n; nw; get shovel; ne; n");
cmds("n; w; n; w; n; w; s; w; w; n; w; s; e; s; e; n; e; s; w; n; w; s; w; n; w; s; w; n; e; n; e; n");
cmds("e; e; n; e; s; e; e; s; e; n; e; n; e; s; s; s; w; w; s; e; n; w; s; dig in ground; drop shovel");
cmds("get stamp; n; e; s; w; n; e; e; n; n; n; w; s; w; s; w; n; w; w; n; w; s; w; w; s; w; s; w; s");
cmds("e; n; e; s; e; n; e; s; e; n; w; s; w; n; w; n; e; s; e; e; n; e; s; e; s; e; s; s; n; e; n");
cmds("get ball; put it in cannon; open matchbox; get match; light it; light fuse with match");
cmds("open compartment; get mask; e; e; drop flashlight; wear skis; d; remove skis; drop them");
cmds("get match; light candle with fire; put match in wax; s; w; dive; d; d; w; u; u; n; light match");
cmds("light candle with match; n; u; pull chain; burn rope with candle; enter right end of plank");
cmds("wait; drop all but candle; get ladder; put it in hole; d; get ladder; hang it on hooks");
cmds("examine safe; read plaque; turn dial left 4; turn it right 5; turn it left 7; open safe");
cmds("get film; u; get all; u; e; e; get flashlight");
fetch("rusty bucket", "bucket");
walk("Garden, North");
cmd("fill bucket with water");
walk("Closet");
// The closet sinks under the full bucket and rises again as it leaks.
cmds("hang bucket on third peg; out; u; open door; in; wait");
while !in_room("Attic") { cmds("wait; open door; n"); }
cmds("open panel; open trunk; get hydrant; get peg; read note; d");
cmds("open closet door; in; put chipped peg in hole");
// The props break; the third blow fells Herman, and the saw is then two turns away.
fn blows() { peek(155) }
let props = #{
    "gun": "gun", "big stick": "stick", "hairy club": "club", "glowing mop": "mop", "giant nail clippers": "clippers",
    "elvish sword of great antiquity": "sword", "salivating hedge shears": "shears",
};
for prop in props.keys() {
    if blows() < 3 && within(prop, "Prop Vault") { cmds(`get ${props[prop]}; hit herman with ${props[prop]}`); }
}
cmd("untie hildegarde");
