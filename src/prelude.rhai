// Functions every script can use, built on the host functions.

/// Run commands separated by semicolons.
fn cmds(list) {
    for command in list.split(";") { command.trim(); cmd(command); }
}

/// Type a command, a list of commands separated by semicolons, or call a closure.
fn act(step) {
    if type_of(step) == "Fn" { step.call(); } else { cmds(step); }
}

/// Wait for a condition.
fn wait_until(condition) { wait_until(condition, "wait"); }

/// Take a step again and again until a condition holds.
fn wait_until(condition, step) {
    while !condition.call() { act(step); }
}

/// The same in a story that asks at a prompt whether to go on waiting. Say yes until the condition holds.
fn wait_until(condition, step, prompt) {
    let asked = || holds(prompt);
    wait_until(condition, || if asked.call() { cmd("yes"); } else { act(step); });
    if asked.call() { cmd("no"); }
}

/// From now on, answer yes wherever the story asks at a prompt. `off("answer")` ends it.
fn answer_yes(prompt) {
    on("answer", || holds(prompt), || wait_until(|| !holds(prompt), "yes"));
}

/// Take a step after which a condition must hold. A refused command then fails here, not later.
fn must(step, condition) {
    act(step);
    if !condition.call() { throw `${step} did not work`; }
}

/// Whether a condition would hold after a step, without taking it.
fn would(step, condition) {
    predict(|| { act(step); condition.call() }) == true
}

/// Take a step once it will lead to a condition. Until then pass turns with another step, which has
/// to draw a random number or change the state.
fn when_lucky(step, condition, pass) {
    wait_until(|| would(step, condition), pass);
    act(step);
}

/// The same for a step that needs preparation, which passing a turn undoes.
fn when_lucky(step, condition, pass, prepare) {
    act(prepare);
    when_lucky(step, condition, || { act(pass); act(prepare); });
}

/// Take the first step after which a condition holds. Returns false if there is none.
fn choose(steps, condition) {
    for step in steps {
        if would(step, condition) {
            act(step);
            return true;
        }
    }
    false
}

/// Run commands or closures in a room, walking back before each one.
fn at(room, steps) {
    for step in steps {
        walk(room);
        act(step);
    }
}

/// Go to an object and take it, wherever it is now.
fn fetch(object, word) {
    while !carry(object) {
        walk(object);
        cmd("get " + word);
    }
}

fn fetch(object) { fetch(object, object); }

/// Fetch each pair of an object and its word.
fn fetch_all(items) {
    for item in items { fetch(item[0], item[1]); }
}

/// Go to a room and type a command for each pair whose object the player carries. The phrase is a
/// closure that puts the word into the command.
fn hand_over(items, room, phrase) {
    walk(room);
    for item in items {
        if carry(item[0]) { cmd(phrase.call(item[1])); }
    }
}

/// Bring an object to a room and drop it there.
fn bring(object, word, room) {
    while !within(object, room) {
        fetch(object, word);
        walk(room);
        cmd("drop " + word);
    }
}

/// Press keys separated by spaces.
fn keys(list) {
    for name in list.split(" ") { key(name); }
}

/// Let the timer of the prompt run a number of times.
fn idle(times) {
    for turn in 0..times { tick(); }
}
