// The Witness

story("f9114633540afa98c3bb97d1b07ffafd0c0aa20ce179d48aa7e5f46953e0904d");
win("pc=16dfc");
let question = "prompt=f012";

answer_yes(question);
cmds("n; n; ring bell; e");
wait_until(|| in_room("office"));
cmds("sit on wooden chair; read note");
wait_until(|| within("muddy handgun", "office path"));
cmds("stand up; push button; examine clock; get keys; examine keyhole; unlock back door");
cmds("open back door; e; s; get muddy handgun; n; w; analyze powder; examine window");
cmds("get green wire; w; n; n; open butler's door; w; open mystery book; get receipt");
cmds("read receipt; e; s; s; unlock garage door; open garage door; s; unlock workshop door");
cmds("open workshop door; e; wait for duffy; analyze muddy handgun; wait for duffy");
cmds("analyze green wire; wait for duffy");
off("answer");
// Monica is #68.
wait_until(|| within("#68", "#197"), "wait", question);
walk("#197");
wait_until(|| within("#68", "#197"), "wait", question);
cmd("ask monica about mr. linder");
wait_until(|| within("#68", "#207"), "wait", question);
walk("#207");
cmds("handcuff monica; search monica; unlock clock; open clock; search monica");
wait_until(|| peek(13) == 0, "wait", question);
cmds("arrest monica; yes");
