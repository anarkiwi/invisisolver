// deadline
story("df14b33428bff5057b6569427da5d9be3ccb92497b6d2d0ea7b1d3821739d629");
fn mcnabb() { here("#159") }
fn asked() { holds("prompt=6ba2") }
win("pc=152cd");

cmds("n; open door");
walk("Library");
cmds("examine rug; get cup; get calendar; get pad; get pencil; rub pad with pencil");
cmd("turn page of calendar");
walk("Foyer");
cmd("open door");
walk("Garden Path");
while !(peek(106) == 1 && mcnabb()) {
    if asked() {
        cmd("y");
    } else {
        cmd("wait for mcnabb");
    }
}
if asked() {
    cmd("n");
}
cmd("mcnabb, show me the holes");
while !in_room("Among the Roses") {
    cmd("follow mcnabb");
}
cmds("examine holes; examine ground");
while !carry("fragment") {
    cmd("dig around holes");
}
cmd("analyze fragment for loblo");
walk("Front Path");
cmd("open door");
walk("Living Room");
while !(peek(65) == 1) {
    if asked() {
        cmd("y");
    } else {
        cmd("wait");
    }
}
if asked() {
    cmd("n");
}
cmd("show calendar to george");
while !holds("in=#153:George's Bedroom") {
    if asked() {
        cmd("y");
    } else {
        cmd("wait");
    }
}
if asked() {
    cmd("n");
}
walk("Library");
cmds("open balcony door; n");
while !holds("in=#153:Hidden Closet") {
    if asked() {
        cmd("y");
    } else {
        cmd("wait");
    }
}
if asked() {
    cmd("n");
}
while !(peek(73) >= 10) {
    if asked() {
        cmd("y");
    } else {
        cmd("wait 1 minute");
    }
}
if asked() {
    cmd("n");
}
cmds("s; examine bookshelf; push black button; get new will; examine safe; get papers");
cmd("read papers");
walk("Living Room");
if !holds("in=#157:Living Room") {
    while !holds("in=#157:Living Room") {
        cmd("wait 5 minutes");
    }
}
cmds("baxter, what about focus; show papers to baxter");
while !carry("lab report") {
    if asked() {
        cmd("y");
    } else {
        cmd("wait");
    }
}
if asked() {
    cmd("n");
}
cmds("show lab report to dunbar; show lab report to baxter; accuse dunbar; e");
while !here("#155") {
    if asked() {
        cmd("y");
    } else {
        cmd("wait for dunbar");
    }
}
if asked() {
    cmd("n");
}
while !(peek(32) == 1) {
    cmd("follow dunbar");
}
cmds("get ticket; read ticket; show ticket to dunbar");
walk("Shed");
while !(here("#155") && here("#157")) {
    if asked() {
        cmd("y");
    } else {
        cmd("wait");
    }
}
if asked() {
    cmd("n");
}
cmd("arrest baxter and dunbar");
