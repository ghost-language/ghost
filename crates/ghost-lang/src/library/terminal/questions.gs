// The colour of what somebody can act on, which every part shares.
const accent = style({ color: "magenta" });
const quiet = style({ dim: true });
const strong = style({ bold: true });
const wrong = style({ color: "red" });
const under = style({ reverse: true });

class TextField extends App {
    text = "";
    cursor = 0;
    placeholder = "";
    secret = false;

    constructor(options = {}) {
        expectOptions("new TextField()", options, { text: "string", placeholder: "string", secret: "boolean" });
        this.change(options.text ?? "");
        this.placeholder = options.placeholder ?? "";
        this.secret = options.secret ?? false;
    }

    change(text) {
        this.text = text;
        this.cursor = text.length();
    }

    key(key) {
        const end = this.text.length();
        switch (key) {
            case "left", "ctrl+b" { this.cursor = math.max(0, this.cursor - 1); }
            case "right", "ctrl+f" { this.cursor = math.min(end, this.cursor + 1); }
            case "home", "ctrl+a" { this.cursor = 0; }
            case "end", "ctrl+e" { this.cursor = end; }
            case "ctrl+left", "alt+left", "alt+b" { this.cursor = this.wordBefore(); }
            case "ctrl+right", "alt+right", "alt+f" { this.cursor = this.wordAfter(); }
            case "backspace", "ctrl+h" { this.cut(math.max(0, this.cursor - 1), this.cursor); }
            case "delete", "ctrl+d" { this.cut(this.cursor, math.min(end, this.cursor + 1)); }
            case "ctrl+w", "alt+backspace" { this.cut(this.wordBefore(), this.cursor); }
            case "ctrl+u" { this.cut(0, this.cursor); }
            case "ctrl+k" { this.cut(this.cursor, end); }
            default { if (key.length() == 1) { this.write(key); } }
        }
    }

    paste(text) { this.write(text.split("\n").join(" ")); }

    write(text) {
        this.text = this.text.slice(0, this.cursor) + text + this.text.slice(this.cursor, this.text.length());
        this.cursor += text.length();
    }

    view() {
        if (this.text == "" and this.placeholder != "") {
            const first = this.placeholder.slice(0, 1);
            return under(first) + quiet(this.placeholder.slice(1, this.placeholder.length()));
        }
        const text = if (this.secret) { "•".repeat(this.text.length()); } else { this.text; };
        const end = text.length();
        const at = if (this.cursor < end) { text.slice(this.cursor, this.cursor + 1); } else { " "; };
        const rest = if (this.cursor < end) { text.slice(this.cursor + 1, end); } else { ""; };
        return text.slice(0, this.cursor) + under(at) + rest;
    }

    private cut(start, end) {
        this.text = this.text.slice(0, start) + this.text.slice(end, this.text.length());
        this.cursor = start;
    }

    private wordBefore() {
        let place = this.cursor;
        while (place > 0 and this.text[place - 1] == " ") { place -= 1; }
        while (place > 0 and this.text[place - 1] != " ") { place -= 1; }
        return place;
    }

    private wordAfter() {
        const end = this.text.length();
        let place = this.cursor;
        while (place < end and this.text[place] == " ") { place += 1; }
        while (place < end and this.text[place] != " ") { place += 1; }
        return place;
    }
}

// What a question looks like while it is asked, and once it is answered.
function asking(question, below) {
    return column([`${accent("?")} ${strong(question)}`, below]);
}

function answered(question, answer) {
    return `${style({ color: "green" })("✓")} ${question} ${accent(answer)}`;
}

class Ask extends App {
    private question;
    private field;
    private check;
    private otherwise;
    private problem = null;
    private isDone = false;

    constructor(question, options) {
        this.question = question;
        this.otherwise = options.default;
        this.check = options.check;
        this.field = new TextField({
            text: options.text,
            placeholder: options.placeholder ?? options.default,
            secret: options.secret,
        });
    }

    async key(key) {
        if (key == "escape") { return this.quit(null); }
        if (key != "enter") {
            this.problem = null;
            return this.field.key(key);
        }
        if (this.field.text == "" and this.otherwise != null) { this.field.change(this.otherwise); }
        const text = this.field.text;
        if (this.check != null) { this.problem = await this.check(text); }
        if (this.problem == null) {
            this.isDone = true;
            this.quit(text);
        }
    }

    paste(text) { this.field.paste(text); }

    view() {
        if (this.isDone) {
            const text = this.field.text;
            return answered(this.question, if (this.field.secret) { "•".repeat(text.length()); } else { text; });
        }
        const problem = if (this.problem != null) { "  " + wrong(this.problem); } else { null; };
        return asking(this.question, column([`${accent("›")} ${this.field.view()}`, problem]));
    }
}

class Confirm extends App {
    private question;
    private answer;
    private isDone = false;

    constructor(question, answer) {
        this.question = question;
        this.answer = answer;
    }

    key(key) {
        switch (key) {
            case "y", "Y" { this.end(true); }
            case "n", "N" { this.end(false); }
            case "escape" { this.quit(false); }
            case "enter" { this.end(this.answer); }
            case "left", "right", "tab", "up", "down" { this.answer = !this.answer; }
        }
    }

    private end(answer) {
        this.answer = answer;
        this.isDone = true;
        this.quit(answer);
    }

    view() {
        if (this.isDone) { return answered(this.question, if (this.answer) { "yes"; } else { "no"; }); }
        const button = (name, isOn) => if (isOn) { under(` ${name} `); } else { quiet(` ${name} `); };
        return asking(this.question, "  " + button("Yes", this.answer) + " " + button("No", !this.answer));
    }
}

class Choose extends App {
    private question;
    private items;
    private many;
    private height;
    private search = new TextField();
    private at = 0;
    private top = 0;
    private chosen = [];
    private isDone = false;

    constructor(question, items, many, height) {
        this.question = question;
        this.items = items;
        this.many = many;
        this.height = height;
    }

    private found() {
        const words = this.search.text.toLowerCase().split(" ");
        return this.items.filter((item) => {
            const label = strip(item.label).toLowerCase();
            return words.every((word) => label.contains(word));
        });
    }

    key(key) {
        const found = this.found();
        const last = found.length() - 1;
        const isSpace = key == " " and this.many;
        if (key == "escape") {
            if (this.search.text == "") { return this.quit(null); }
            this.narrow(() => { this.search.change(""); });
        } else if (key == "enter") {
            if (!this.many) {
                if (last < 0) { return null; }
                this.chosen = [found[this.at]];
            }
            this.isDone = true;
            const answers = this.items.filter((item) => this.has(item)).map((item) => item.value);
            this.quit(if (this.many) { answers; } else { answers[0]; });
        } else if (isSpace or key == "tab" and this.many) {
            if (last >= 0) { this.toggle(found[this.at]); }
        } else if (key == "up" or key == "shift+tab") {
            this.go(if (this.at > 0) { this.at - 1; } else { last; }, last);
        } else if (key == "down" or key == "tab") {
            this.go(if (this.at < last) { this.at + 1; } else { 0; }, last);
        } else if (key == "pageUp") {
            this.go(this.at - this.height, last);
        } else if (key == "pageDown") {
            this.go(this.at + this.height, last);
        } else if (key == "home") {
            this.go(0, last);
        } else if (key == "end") {
            this.go(last, last);
        } else {
            this.narrow(() => { this.search.key(key); });
        }
    }

    paste(text) { this.narrow(() => { this.search.paste(text); }); }

    private narrow(change) {
        const before = this.search.text;
        change();
        if (this.search.text != before) { this.go(0, 0); }
    }

    private go(place, last) {
        this.at = math.max(0, math.min(place, last));
        this.top = math.max(this.at - this.height + 1, math.min(this.top, this.at));
    }

    private has(item) { return this.chosen.some((other) => other.place == item.place); }

    private toggle(item) {
        if (this.has(item)) {
            this.chosen = this.chosen.filter((other) => other.place != item.place);
        } else {
            this.chosen.push(item);
        }
    }

    view() {
        if (this.isDone) {
            const names = this.items.filter((item) => this.has(item)).map((item) => item.label);
            return answered(this.question, if (names.isEmpty()) { "none"; } else { names.join(", "); });
        }
        const found = this.found();
        const end = math.min(found.length(), this.top + this.height);
        const lines = [];
        for (let place in this.top..<end) {
            const item = found[place];
            const mark = if (place == this.at) { accent("› "); } else { "  "; };
            const tick = if (!this.many) { ""; } else if (this.has(item)) { accent("◉ "); } else { quiet("◯ "); };
            lines.push(mark + tick + if (place == this.at) { accent(item.label); } else { item.label; });
        }
        if (found.isEmpty()) { lines.push(quiet("  nothing like that")); }
        const more = found.length() - end + this.top;
        const search = if (this.search.text != "") { `${quiet("/")} ${this.search.view()}`; } else { null; };
        const rest = if (more > 0) { quiet(`  ${more} more`); } else { null; };
        return asking(this.question, column([search, ...lines, rest]));
    }
}

async function ask(question, options = {}) {
    expectQuestion("ask()", question);
    expectOptions("ask()", options, {
        default: "string",
        text: "string",
        placeholder: "string",
        secret: "boolean",
        check: "function",
    });
    if (isPlayed() or isInteractive()) { return await run(new Ask(question, options)); }
    while (true) {
        let text = readLine(`${question} `);
        if (text == null) { return options.default; }
        if (text == "" and options.default != null) { text = options.default; }
        const problem = if (options.check != null) { await options.check(text); } else { null; };
        if (problem == null) { return text; }
        console.log(problem);
    }
}

async function confirm(question, options = {}) {
    expectQuestion("confirm()", question);
    expectOptions("confirm()", options, { default: "boolean" });
    const usual = options.default ?? true;
    if (isPlayed() or isInteractive()) { return await run(new Confirm(question, usual)); }
    while (true) {
        const text = readLine(`${question} (${if (usual) { "Y/n"; } else { "y/N"; }}) `);
        if (text == null) { return false; }
        switch (text.trim().toLowerCase()) {
            case "" { return usual; }
            case "y", "yes" { return true; }
            case "n", "no" { return false; }
            default { console.log("write yes or no"); }
        }
    }
}

async function choose(question, items, options = {}) {
    expectQuestion("choose()", question);
    expectOptions("choose()", options, { many: "boolean", height: "number" });
    const all = choices(items);
    const many = options.many ?? false;
    if (isPlayed() or isInteractive()) { return await run(new Choose(question, all, many, options.height ?? 8)); }
    console.log(question);
    for (let item in all) { console.log(`  ${item.place + 1}. ${item.label}`); }
    while (true) {
        const text = readLine(if (many) { "Numbers: "; } else { "Number: "; });
        if (text == null) { return null; }
        const picked = pick(text, all.length());
        if (picked != null and (many or picked.length() == 1)) {
            const answers = picked.map((place) => all[place].value);
            return if (many) { answers; } else { answers[0]; };
        }
        console.log(`write ${if (many) { "numbers"; } else { "a number"; }} from 1 to ${all.length()}`);
    }
}

const turns = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

class Spinner extends App {
    private title;
    private work;
    private at = 0;
    private isDone = false;
    private hasFailed = false;

    constructor(title, work) {
        this.title = title;
        this.work = work;
    }

    async start() {
        this.every(80, () => { this.at = (this.at + 1) % turns.length(); });
        try { await this.work; } catch (error) { this.hasFailed = true; }
        this.isDone = true;
        this.quit();
    }

    view() {
        const mark = if (this.hasFailed) {
            wrong("✗");
        } else if (this.isDone) {
            style({ color: "green" })("✓");
        } else {
            accent(turns[this.at]);
        };
        return `${mark} ${this.title}`;
    }
}

async function spin(title, work) {
    expectQuestion("spin()", title);
    const going = if (type(work) == "function") { work(); } else { work; };
    if (isPlayed() or isInteractive()) { await run(new Spinner(title, going)); } else { console.log(title); }
    return await going;
}

function barOf(title, done, total, start) {
    const time = seconds() - start;
    const head = if (title == "") { ""; } else { title + " "; };
    if (total == null) { return `${head}${accent(done)}`; }
    const share = if (total == 0) { 1; } else { done / total; };
    const size = math.max(10, math.min(30, width() - measure(head) - 30));
    const full = math.round(share * size);
    const bar = accent("━".repeat(full)) + quiet("━".repeat(size - full));
    const left = if (done > 0 and done < total and time > 1) {
        quiet(` ${math.ceil(time / done * (total - done))}s left`);
    } else {
        "";
    };
    return `${head}${bar} ${math.floor(share * 100)}%${quiet(` ${done}/${total}`)}${left}`;
}

function steps(items, title, total) {
    const start = seconds();
    let done = 0;
    step(() => barOf(title, done, total, start), true);
    for (let item in items) {
        yield item;
        done += 1;
        step(() => barOf(title, done, total, start), false);
    }
    step(() => barOf(title, done, total, start), true);
    endSteps();
}

function progress(items, title = "") {
    return steps(items, title, countOf(items));
}

parts.push(TextField);
parts.push(ask);
parts.push(confirm);
parts.push(choose);
parts.push(spin);
parts.push(progress);
