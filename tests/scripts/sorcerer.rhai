// Sorcerer

story("8f8522b06a97414d9f682a6c531cdf868b53518693429310a4089446b6012654");
win("pc=16806");
lose(|| holds("prompt=78ef") && !won());

cmds("wait; frotz book; get up; w; read note; drop it; w; open desk; get box and journal");
cmds("look behind tapestry; get key; open journal; read it; drop journal and key; e; s; s; w");
cmds("get vial, calendar and matchbook; e; open receptacle; read matchbook");
cmds("put it in receptacle; e; get scroll; read it; gnusto meef spell; w; d");
// Global 26 is the next button of the code.
wait_until(|| flag("sturdy trunk", 15), || cmd(`press ${["black", "gray", "red", "purple", "white"][peek(26) - 1]} button`));
cmds("get scroll; read it; open vial; drink ochre potion; drop vial; u; open receptacle");
cmds("get orange vial; n; w; get scroll; read it; gnusto gaspar spell; aimfiz belboz; ne; e");
cmds("ne; learn pulver; pulver river; d; ne; get guano, scroll and amber vial; read scroll");
cmds("gnusto fweep spell; d; s; get indigo vial; w; d; w; sw; sw; w; learn izyuk spell");
cmds("again; izyuk me; w; w; n; get coin; s; e; izyuk me; e; e; ne; ne; e; e; wake gnome");
cmds("give coin to gnome; search gnome; e; e; n; n; sleep; learn fweep; learn fweep");
cmds("learn fweep; learn fweep; learn fweep; drop all; e; fweep me; n; e; s; s; w; d; e; e");
cmds("n; n; u; u; s; e; get scroll; read it; put it in hole; fweep me; w; w; s; e; d; d; w");
cmds("w; u; u; n; n; d; e; fweep me; s; e; n; d; w; s; w; u; w; wait; wait; get all; s; s; e");
cmds("open box; drop box; get amulet and scroll; gnusto swanzo spell; learn izyuk; w; w; w");
cmds("w; u; u; w; w; izyuk me; ne; se; e; lower flag; examine it; drop calendar");
cmds("get aqua vial; e; look in cannon; put guano in cannon; get scroll; read it; w; w");
cmds("learn izyuk; izyuk me; nw; sw; w; d; d; s; s; sw; w; give coin to gnome; w; w; s");
cmds("sleep; open aqua vial; drink potion; drop aqua vial; get ball; throw it at rabbit");
cmds("read glittering scroll; gnusto malyon spell; n; e; e; ne; s; yonk malyon spell");
cmds("learn malyon; malyon dragon; s; open orange vial; frotz me; e; drink potion");
cmds("throw all but book into lower chute; give book to twin; e");
let combination = peek(52);
cmd(`turn dial to ${combination}`);
cmds("open door; e; get rope; u; nw; get timber; nw; w; tie rope to timber");
cmds("put timber across chute; throw rope into chute; d; get shimmering scroll; read it");
cmds("golmac me; open lamp; get smelly scroll; d; wait; wait");
cmd(`say to twin "the combination is ${combination}"`);
cmds("d; wait; sleep; learn meef, meef and swanzo; drop all; e; d; meef weeds; open crate");
cmds("get suit; u; w; get all; wear suit; ne; n; meef vines; w; w; open white door");
cmds("vardik me; swanzo belboz");
