// plunderedhearts
story("3ca0810d1132de6fcd41ecb2c616f5f60c029ee1264e8757fcc274972af069b2");
win("pc=1cc3e");
lose(|| holds("prompt=78e9") && !holds("pc=1cc3e"));
watch("pc=1cc3e");

cmds("z; stand up; z; z; get coffer; z; hit crulley with coffer; z; z; read missive; yes; z");
cmds("z; stand up; z; z; z; n; open cupboard; in; get clothes; remove frock; tear it");
cmds("wear breeches; wear shirt; out; z; d; n; n; get bottle; s; s; open coffer");
cmds("get invitation; u; s; smash window with coffer; s; climb rope; u; u; u; u; n; n");
cmds("examine barrels; dip rag in water; open hatch; d; throw rag at fire; u; n");
cmds("examine winch; raise lever; in; get dagger; out; s; s; sit in cask");
cmds("cut line with dagger; cut line with dagger; get pork; z; z; get out of cask; w; n; w");
cmds("n; e; z; get garter; w; s; ne; u; remove clothes; get gown; wear it; n; e; d");
cmds("show invitation to butler; s; z; z; z; z; e; n; n; examine bookcase; get treatise");
cmds("get hat; press island; n; d; e; e; get key; get horn; w; w; s; examine bottle");
cmds("read label; put laudanum on pork; give pork to crocodile; z; z; s; w");
cmds("unlock door with key; open it; n; give garter to papa; s; e; n; n; u; s; s; w; s; z; z");
cmds("z; n; z; z; z; n; u; e; open door; n; drink wine; pour wine in green goblet");
cmds("pour wine in blue goblet; put laudanum in blue goblet; get spices");
cmds("blow spices at lafond; get tray; wave it in moonlight; s; give blue goblet to butler");
cmds("z; z; z; z; s; w; d; e; n; open portrait; n; d; s; s; get rapier; attack crulley");
cmds("again; wake falcon with salts; unlock chain with brooch; n; n; u; s; s; w; u; e; s");
cmds("untie rope; climb down rope; get all; s; s; s; z; z; yes; get pistol; load it");
cmd("shoot crulley");
