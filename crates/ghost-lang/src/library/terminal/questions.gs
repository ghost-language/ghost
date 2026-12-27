// What a question looks like while it is asked, and once it is answered.
function asking(question, below) {
    return (
        <Column>
            {accent("?")} {strong(question)}
            {below}
        </Column>
    );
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

        return asking(
            this.question,
            <Column>
                {accent("›")} {this.field}
                {if (this.problem != null) { "  " + wrong(this.problem); }}
            </Column>,
        );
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
    private many;
    private list;
    private isDone = false;

    constructor(question, items, many, height) {
        this.question = question;
        this.many = many;
        this.list = new List(items, { many, height, search: true });
    }

    key(key) {
        if (key == "escape" and this.list.words == "") { return this.quit(null); }
        if (key != "enter") { return this.list.key(key); }
        const answers = this.list.chosen;
        if (this.many or !answers.isEmpty()) {
            this.isDone = true;
            this.quit(if (this.many) { answers; } else { answers[0]; });
        }
    }

    paste(text) { this.list.paste(text); }
    mouse(event) { this.list.mouse(event); }

    view() {
        if (!this.isDone) { return asking(this.question, this.list.view()); }
        const names = this.list.labels;

        return answered(this.question, if (names.isEmpty()) { "none"; } else { names.join(", "); });
    }
}

async function ask(question, options = {}) {
    expect("ask()", question, "string");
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
    expect("confirm()", question, "string");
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
    expect("choose()", question, "string");
    expectOptions("choose()", options, { many: "boolean", height: "size" });
    const all = choices("choose()", items);
    const many = options.many ?? false;
    if (isPlayed() or isInteractive()) { return await run(new Choose(question, items, many, options.height ?? 8)); }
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

class Spin extends App {
    private title;
    private work;
    private spinner = new Spinner();
    private isDone = false;
    private hasFailed = false;

    constructor(title, work) {
        this.title = title;
        this.work = work;
    }

    async start() {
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
            this.spinner.view();
        };

        return `${mark} ${this.title}`;
    }
}

async function spin(title, work) {
    expect("spin()", title, "string");
    const going = if (type(work) == "function") { work(); } else { work; };
    if (isPlayed() or isInteractive()) { await run(new Spin(title, going)); } else { console.log(title); }

    return await going;
}

function barOf(title, done, total, start) {
    const time = seconds() - start;
    const head = if (title == "") { ""; } else { title + " "; };
    if (total == null) { return `${head}${accent(done)}`; }
    const share = if (total == 0) { 1; } else { done / total; };
    const size = math.max(10, math.min(30, width() - measure(head) - 30));
    const bar = meter(share, { width: size, label: "" });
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

parts.ask = ask;
parts.confirm = confirm;
parts.choose = choose;
parts.spin = spin;
parts.progress = progress;
