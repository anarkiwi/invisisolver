// wishbringer
story("aced63a8dcaddc64119ce871ba0170fcdbfb07bf0fdb0eeec2b770f0b279fba1");
win("pc=18133");
lose(|| holds("prompt=a0e8") && !holds("pc=18133"));
watch("pc=18133");
let word = "";

cmds("s; wait; get envelope; n; w; w; yes; n; w; e; d; get bone; u; s; e; e; e");
cmds("give bone to poodle; n; wait; get note; n; look in fountain; get coin; n; n; n; n; e");
cmds("u; w; n; u; e; s; u; open door; in; wait; wait; give envelope to woman; open envelope");
cmds("read letter to woman; wait; get can; wait; wait; d; n; w; d; s; e; d; break branch");
cmds("get it; w; open can; get can; squeeze it; drop can; get wishbringer; open gate; s; s");
cmds("w; s; look in pit; put branch in pit; get branch; drop branch; dig in sand");
cmds("get whistle; blow it; w; wait; get hat; wait; blow whistle; s; yes; e; d; n; e");
cmds("push bunk; drop all; u; get blanket; d; get all; n; e; put blanket on grue");
cmds("open fridge; get worm; w; w; open stump; u; n; e; e; s; open mailbox; wait; wait; wait");
cmds("n; e; give hat to pelican");
word = #{"0": "kaluze", "1": "fratto", "2": "sorkin"}[peek(209).to_string()];
cmds("w; w; s; z; z; s; look in fountain; put worm in fountain; get token; e; buy ticket; in");
cmds("show ticket to gravedigger; n; examine floor; get glasses; out; out; yes; e; wait");
cmds("wait; s; put token in slot; push joystick west; again; push it south; again");
cmds("press button; yes; yes");
cmd(`say ${word}`);
cmds("s; wait; give note to mr crisp; get coat; look in coat; get key; unlock chain with key");
cmds("pull lever; get note; read it; open hatch; u; u; wear glasses; get broom");
cmds("examine panel; push second switch; d; remove glasses; push painting; turn crank; n; n");
cmds("e; alexis, heel; open door; in; get steel key; out; wait; n");
cmds("unlock door with steel key; in; wait; s; smash case with broom; examine sculpture");
cmds("insert wishbringer in sculpture; yes; yes; knock on door");
