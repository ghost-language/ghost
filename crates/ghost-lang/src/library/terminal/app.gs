// The apps that run. The one that was started last has the keys and is what is seen.
let shown = [];
// How often the terminal has been taken, so that what is left from before knows that it is.
let turn = 0;
// What plays the terminal in a test.
let simulation = null;

function isPlayed() { return simulation != null and simulation.isRunning; }

abstract class App {
    view();
    toString() { return this.view(); }

    start() {}
    key(key) {}
    paste(text) {}
    mouse(event) {}
    resize(width, height) {}
    // Only if `run()` is asked for it, and the terminal can tell.
    release(key) {}
    // Whether the window has the keyboard now.
    focused(isFocused) {}
    interrupt() { if (isPlayed()) { simulation.stop(); } else { interrupt(); } }

    get isRunning() { return entryOf(this) != null; }

    quit(answer = null) {
        const entry = entryOf(this);
        if (entry == null) { return; }
        if (!isPlayed() and shown.last().app == this) { draw(this.view()); }
        end(entry);
        entry.done.resolve(answer);
    }

    // Changes what `run()` was told: the title of the window, whether it takes all of it.
    window(options) { change(options); }

    // Gives the terminal back to the shell, until somebody asks for the program again.
    suspend() { if (this.isRunning and !isPlayed()) { suspend(); } }

    every(milliseconds, work) {
        const entry = entryOf(this);
        if (entry == null) { return null; }
        const timer = repeat(entry, milliseconds, work);
        entry.timers = entry.timers.filter((other) => !other.isDone);
        entry.timers.push(timer);

        return timer;
    }
}

function entryOf(app) {
    return shown.find((entry) => entry.app == app);
}

function end(entry) {
    shown = shown.filter((other) => other.app != entry.app);
    if (shown.length() == 0 and !isPlayed()) { close(entry.keeps); }
    for (let timer in entry.timers) { timer.stop(); }
}

function fail(app, error) {
    const entry = entryOf(app);
    if (entry == null) { throw error; }
    end(entry);
    entry.done.reject(error);
}

async function repeat(entry, milliseconds, work) {
    while (true) {
        await wait(milliseconds);
        try {
            await work();
        } catch (error) {
            fail(entry.app, error);

            return;
        }
    }
}

// Calls the method of an app that something is for.
async function tell(app, kind, given) {
    try {
        switch (kind) {
            case "start" { await app.start(); }
            case "key" {
                if (given[0] == "ctrl+c") { await app.interrupt(); } else { await app.key(given[0]); }
            }
            case "paste" { await app.paste(given[0]); }
            case "mouse" { await app.mouse(given[0]); }
            case "resize" { await app.resize(given[0], given[1]); }
            case "release" { await app.release(given[0]); }
            case "focused" { await app.focused(given[0]); }
            case "over" { await app.interrupt(); }
        }
    } catch (error) {
        fail(app, error);
    }
}

async function listen(mine) {
    while (mine == turn and shown.length() > 0) {
        const app = shown.last().app;
        if (isCaughtUp()) {
            try {
                draw(app.view());
            } catch (error) {
                fail(app, error);
                continue;
            }
        }
        const event = await next();
        if (event != null and mine == turn and shown.length() > 0) {
            tell(shown.last().app, event[0], event.slice(1, event.length()));
        }
    }
}

function begin(app) {
    const entry = { app: app, done: new Promise(), keeps: true, timers: [] };
    shown.push(entry);
    whenStopped(entry.done, () => app.quit());

    return entry;
}

async function run(app, options = {}) {
    expectApp(app, entryOf(app) != null);
    const isFirst = !isPlayed() and (shown.length() == 0 or !isOpen());
    let keeps = true;
    if (isFirst) {
        shown = [];
        keeps = open(app, options);
        turn += 1;
    }
    const entry = begin(app);
    entry.keeps = keeps;
    if (isPlayed()) { simulation.latest = app; }
    tell(app, "start", []);
    if (isFirst) { listen(turn); }

    return await entry.done;
}

class Simulation {
    private isOver = false;
    private problem = null;
    private latest = null;
    private size;
    private result = null;

    constructor(app, options) {
        this.size = sizeOf(app, options);
        playIn(this.size);
        turn += 1;
        shown = [];
        simulation = this;
        if (type(app) == "function") {
            this.follow(app);
        } else {
            this.follow(() => run(app));
        }
    }

    get isRunning() { return !this.isOver; }
    get answer() { return this.result; }
    get width() { return this.size[0]; }
    get height() { return this.size[1]; }

    get text() {
        const app = if (!this.isOver and shown.length() > 0) { shown.last().app; } else { this.latest; };
        if (app == null) { return ""; }
        playIn(this.size);
        const text = seen(app.view(), this.width, this.height);
        if (this.isOver) { playIn(null); }

        return text;
    }

    toString() { return this.text; }

    async press(...keys) {
        for (let key in keys) {
            expectKey(key);
            await this.send("key", [key]);
        }
    }

    async type(text) {
        for (let key in keysOf(text)) { await this.send("key", [key]); }
    }

    async paste(text) { await this.send("paste", [text]); }

    async click(column, row) {
        for (let action in ["press", "release"]) {
            await this.send("mouse", [{ action: action, button: "left", column: column, row: row }]);
        }
    }

    async resize(width, height) {
        this.size = resized(this, { width, height });
        if (this.isRunning) { playIn(this.size); }
        await this.send("resize", this.size);
    }

    // What Ctrl-C does to a program, but for the test that plays it.
    private stop() {
        this.isOver = true;
        playIn(null);
        for (let entry in shown) { end(entry); }
    }

    private async send(kind, given) {
        if (this.isRunning and shown.length() > 0) { tell(shown.last().app, kind, given); }
        await wait(0);
        if (this.problem != null) {
            const problem = this.problem;
            this.problem = null;
            throw problem;
        }
    }

    private async follow(work) {
        try { this.result = await work(); } catch (error) { this.problem = error; }
        this.isOver = true;
        playIn(null);
    }
}

function simulate(app, options = {}) {
    expectSimulated(app);

    return new Simulation(app, options);
}

const parts = { App, run, simulate };
