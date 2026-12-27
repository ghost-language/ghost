// What nobody should have to write again. Each of these is an app, so it runs by itself or as a
// part of another, which gives it keys and says where it is.

// The colour of what somebody can act on, which every part shares.
const accent = style({ color: "magenta" });
const quiet = style({ dim: true });
const strong = style({ bold: true });
const wrong = style({ color: "red" });
const under = style({ reverse: true });

// A text with the cursor in it. The rest can have a style of its own.
function withCursor(text, at, paint = (text) => text) {
    const end = text.length();
    const under = style({ reverse: true });
    if (at >= end) { return text + under(" "); }
    const before = if (at > 0) { paint(text.slice(0, at)); } else { ""; };
    const after = if (at + 1 < end) { paint(text.slice(at + 1, end)); } else { ""; };

    return before + under(text.slice(at, at + 1)) + after;
}

// Keeps a place in view: the first line that is shown, of so many.
function follow(top, at, height) {
    return math.max(at - height + 1, math.min(top, at));
}

const spinners = {
    dots: { frames: ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"], time: 80 },
    dot: { frames: ["⣾", "⣽", "⣻", "⢿", "⡿", "⣟", "⣯", "⣷"], time: 100 },
    jump: { frames: ["⢄", "⢂", "⢁", "⡁", "⡈", "⡐", "⡠"], time: 100 },
    line: { frames: ["|", "/", "-", "\\"], time: 100 },
    points: { frames: ["∙∙∙", "●∙∙", "∙●∙", "∙∙●"], time: 150 },
    pulse: { frames: ["█", "▓", "▒", "░", "▒", "▓"], time: 120 },
    bounce: { frames: ["▁", "▃", "▄", "▅", "▆", "▇", "▆", "▅", "▄", "▃"], time: 90 },
    moon: { frames: ["🌑", "🌒", "🌓", "🌔", "🌕", "🌖", "🌗", "🌘"], time: 120 },
    globe: { frames: ["🌍", "🌎", "🌏"], time: 220 },
    monkey: { frames: ["🙈", "🙉", "🙊"], time: 330 },
};

class Spinner extends App {
    title = "";
    private frames;
    private time;
    private paint = accent;
    private since = seconds();

    constructor(options = {}) {
        expectOptions("new Spinner()", options, { title: "string", kind: spinners.keys(), frames: "some", time: "size", color: "color" });
        const kind = spinners[options.kind ?? "dots"];
        this.title = options.title ?? "";
        this.frames = options.frames ?? kind.frames;
        this.time = options.time ?? kind.time;
        if (options.color != null) { this.paint = style({ color: options.color }); }
    }

    view() {
        later(this.time);
        const at = math.floor((seconds() - this.since) * 1000 / this.time) % this.frames.length();
        const mark = this.paint(this.frames[at]);

        return if (this.title == "") { mark; } else { `${mark} ${this.title}`; };
    }
}

// A time as people write it, with or without tenths.
function clock(milliseconds, hasTenths) {
    const all = if (hasTenths) { math.floor(milliseconds / 100) / 10; } else { math.ceil(milliseconds / 1000); };
    const whole = math.floor(all);
    const two = (number) => `${number}`.padStart(2, "0");
    const hours = math.floor(whole / 3600);
    const minutes = math.floor(whole / 60) % 60;
    const start = if (hours > 0) { `${hours}:${two(minutes)}`; } else { `${minutes}`; };
    const tenths = if (hasTenths) { `.${math.round((all - whole) * 10) % 10}`; } else { ""; };

    return `${start}:${two(whole % 60)}${tenths}`;
}

class Stopwatch extends App {
    // When it was started, and what had passed before that.
    private since = null;
    private before = 0;

    get isGoing() { return this.since != null; }
    get time() { return this.before + if (this.since == null) { 0; } else { (seconds() - this.since) * 1000; }; }

    start() { this.since = this.since ?? seconds(); }

    stop() {
        this.before = this.time;
        this.since = null;
    }

    reset() {
        this.before = 0;
        if (this.isGoing) { this.since = seconds(); }
    }

    key(key) {
        switch (key) {
            case " " { if (this.isGoing) { this.stop(); } else { this.start(); } }
            case "r" { this.reset(); }
            case "enter", "escape", "q" { this.quit(this.time); }
        }
    }

    view() {
        if (this.isGoing) { later(100); }

        return clock(this.time, true);
    }
}

class Timer extends App {
    private whole;
    private watch = new Stopwatch();

    constructor(milliseconds) {
        expect("new Timer()", milliseconds, "amount");
        this.whole = milliseconds;
    }

    get isGoing() { return this.watch.isGoing and !this.isOver; }
    get isOver() { return this.left == 0; }
    get left() { return math.max(0, this.whole - this.watch.time); }

    start() {
        this.watch.start();
        if (this.isRunning) { this.every(50, () => { if (this.isOver) { this.quit(true); } }); }
    }

    stop() { this.watch.stop(); }
    reset() { this.watch.reset(); }

    key(key) {
        switch (key) {
            case " " { if (this.isGoing) { this.stop(); } else { this.watch.start(); } }
            case "r" { this.reset(); }
            case "escape", "q" { this.quit(false); }
        }
    }

    view() {
        if (this.isGoing) { later(100); }

        return clock(this.left, false);
    }
}

class TextField extends App {
    text = "";
    cursor = 0;
    placeholder = "";
    secret = false;
    width = null;
    limit = null;
    // What may be meant, of which the first that begins like the text is shown.
    suggestions = [];
    // Whether it has the keys, and so shows where they go.
    isFocused = true;
    // The first character that is seen when there is no room for all.
    private first = 0;

    constructor(options = {}) {
        expectOptions("new TextField()", options, {
            text: "string",
            placeholder: "string",
            secret: "boolean",
            width: "size",
            limit: "size",
            suggestions: "list",
            isFocused: "boolean",
        });
        this.limit = options.limit;
        this.width = options.width;
        this.suggestions = options.suggestions ?? [];
        this.isFocused = options.isFocused ?? true;
        this.change(options.text ?? "");
        this.placeholder = options.placeholder ?? "";
        this.secret = options.secret ?? false;
    }

    // What is still missing from the suggestion that fits.
    private get rest() {
        const meant = this.meant;

        return if (meant == null) { ""; } else { meant.slice(this.text.length(), meant.length()); };
    }

    // The suggestion that fits, if the cursor is where it would go on.
    private get meant() {
        const text = this.text.toLowerCase();
        const count = this.text.length();
        if (count == 0 or this.cursor < count) { return null; }

        return this.suggestions.find((other) => other.length() > count and other.toLowerCase().startsWith(text));
    }

    change(text) {
        this.text = if (this.limit == null) { text; } else { text.slice(0, math.min(this.limit, text.length())); };
        this.cursor = this.text.length();
        this.first = 0;
    }

    key(key) {
        const end = this.text.length();
        if ((key == "tab" or key == "right" or key == "end") and this.meant != null) { return this.change(this.meant); }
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
        if (this.limit != null) { text = text.slice(0, math.min(text.length(), math.max(0, this.limit - this.text.length()))); }
        this.text = this.text.slice(0, this.cursor) + text + this.text.slice(this.cursor, this.text.length());
        this.cursor += text.length();
    }

    view() {
        if (this.text == "" and this.placeholder != "") {
            const text = if (this.width == null) { this.placeholder; } else { truncate(this.placeholder, this.width); };

            return if (this.isFocused) { withCursor(text, 0, quiet); } else { quiet(text); };
        }
        const text = if (this.secret) { "•".repeat(this.text.length()); } else { this.text; };
        const all = text + this.rest;
        const [first, end] = if (this.width == null) {
            [0, all.length()];
        } else {
            windowOf(all, this.first, this.cursor, this.width);
        };
        this.first = first;
        const known = math.min(end, text.length());
        const shown = text.slice(first, known);
        if (!this.isFocused) { return shown; }
        if (known == end) { return withCursor(shown, this.cursor - first); }

        return shown + withCursor(all.slice(known, end), 0, quiet);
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

class List extends App {
    at = 0;
    height;
    many;
    private items;
    private draw;
    private search = null;
    private top = 0;
    private marked = [];
    private isPaged;

    constructor(items, options = {}) {
        expectOptions("new List()", options, { height: "size", many: "boolean", search: "boolean", draw: "function", pages: "boolean" });
        this.isPaged = options.pages ?? false;
        this.items = choices("new List()", items, true);
        this.height = options.height ?? 8;
        this.many = options.many ?? false;
        this.draw = options.draw;
        if (options.search ?? false) { this.search = new TextField(); }
    }

    // What is under the mark, or null if there is nothing.
    get item() { return this.found[this.at]?.value; }
    // Everything that is ticked, or what is under the mark if nothing can be.
    get chosen() { return this.picked().map((item) => item.value); }
    get labels() { return this.picked().map((item) => item.label); }
    get words() { return this.search?.text ?? ""; }

    get found() {
        const words = this.words.toLowerCase().split(" ").filter((word) => word != "");
        if (words.isEmpty()) { return this.items; }

        return this.items.filter((item) => {
            const label = strip(item.label).toLowerCase();

            return words.every((word) => label.contains(word));
        });
    }

    change(items) {
        this.items = choices("list.change()", items, true);
        this.marked = [];
        this.go(this.at);
    }

    toggle() {
        const item = this.found[this.at];
        if (item == null) { return; }
        if (this.has(item)) {
            this.marked = this.marked.filter((place) => place != item.place);
        } else {
            this.marked.push(item.place);
        }
    }

    go(place) {
        const last = this.found.length() - 1;
        this.at = math.max(0, math.min(place, last));
        this.top = if (this.isPaged) {
            this.at - this.at % this.height;
        } else {
            follow(this.top, this.at, this.height);
        };
    }

    // One dot for each page, and which of them is seen.
    private dots() {
        const pages = new Pages(this.found, { size: this.height });
        pages.at = math.floor(this.top / this.height);

        return if (pages.count > 1) { `\n  ${pages.view()}`; } else { null; };
    }

    key(key) {
        const last = this.found.length() - 1;
        if (this.isPaged and this.search == null and (key == "left" or key == "right")) {
            return this.go(this.at + if (key == "left") { -this.height; } else { this.height; });
        }
        // With a search these are letters like any other.
        if (this.search == null and (key == "j" or key == "k")) { return this.key(if (key == "j") { "down"; } else { "up"; }); }
        if (this.many and (key == " " or key == "tab")) { return this.toggle(); }
        switch (key) {
            case "up", "shift+tab" { this.go(if (this.at > 0) { this.at - 1; } else { last; }); }
            case "down", "tab" { this.go(if (this.at < last) { this.at + 1; } else { 0; }); }
            case "pageUp" { this.go(this.at - this.height); }
            case "pageDown" { this.go(this.at + this.height); }
            case "home" { this.go(0); }
            case "end" { this.go(last); }
            case "escape" { this.narrow((search) => { search.change(""); }); }
            default { this.narrow((search) => { search.key(key); }); }
        }
    }

    paste(text) { this.narrow((search) => { search.paste(text); }); }

    mouse(event) {
        if (event.action == "scroll") { this.go(this.at + if (event.button == "up") { -1; } else { 1; }); }
    }

    private narrow(change) {
        if (this.search == null) { return; }
        const before = this.search.text;
        change(this.search);
        if (this.search.text != before) { this.go(0); }
    }

    private picked() {
        if (this.many) { return this.items.filter((item) => this.has(item)); }
        const item = this.found[this.at];

        return if (item == null) { []; } else { [item]; };
    }

    private has(item) { return this.marked.contains(item.place); }

    view() {
        const found = this.found;
        const end = math.min(found.length(), this.top + this.height);
        const lines = [];
        for (let place in this.top..<end) {
            const item = found[place];
            const isHere = place == this.at;
            const mark = if (isHere) { accent("›"); } else { " "; };
            const tick = if (!this.many) { null; } else if (this.has(item)) { accent("◉"); } else { quiet("◯"); };
            const label = if (this.draw != null) {
                this.draw(item.value, isHere);
            } else if (isHere) {
                accent(item.label);
            } else {
                item.label;
            };
            lines.push(<Row gap={1}>{mark}{tick}{label}</Row>);
        }
        if (found.isEmpty()) { lines.push(quiet(if (this.words == "") { "  nothing here"; } else { "  nothing like that"; })); }
        const more = found.length() - end + this.top;
        const search = if (this.words != "") { <Row gap={1}>{quiet("/")}{this.search}</Row>; };
        const rest = if (this.isPaged) {
            this.dots();
        } else if (more > 0) {
            quiet(`  ${more} more`);
        } else {
            null;
        };

        return (
            <Column>
                {search}
                {lines}
                {rest}
            </Column>
        );
    }
}

class Table extends App {
    at = 0;
    height;
    private rows = [];
    private options;
    // What is above the rows, each of them, and what is below, as they are drawn.
    private drawn;
    private top = 0;

    constructor(rows, options = {}) {
        this.height = options.height ?? 8;
        this.options = options;
        this.change(rows);
    }

    // The row under the mark, or null if there is none.
    get item() { return this.rows[this.at]; }

    change(rows) {
        // It is drawn as a whole, so that columns stay as wide as they are when it moves.
        this.drawn = tableParts(rows, this.options);
        this.rows = rows;
        this.go(this.at);
    }

    go(place) {
        this.at = math.max(0, math.min(place, this.rows.length() - 1));
        this.top = follow(this.top, this.at, this.height);
    }

    key(key) {
        switch (key) {
            case "up", "k" { this.go(this.at - 1); }
            case "down", "j" { this.go(this.at + 1); }
            case "pageUp" { this.go(this.at - this.height); }
            case "pageDown" { this.go(this.at + this.height); }
            case "home" { this.go(0); }
            case "end" { this.go(this.rows.length() - 1); }
        }
    }

    mouse(event) {
        if (event.action == "scroll") { this.go(this.at + if (event.button == "up") { -1; } else { 1; }); }
    }

    view() {
        const count = this.rows.length();
        const end = math.min(count, this.top + this.height);
        const lines = [aside(this.drawn.above, " ")];
        for (let place in this.top..<end) {
            const line = this.drawn.rows[place];
            lines.push(if (place == this.at) { aside(strong(accent(line)), accent("›")); } else { aside(line, " "); });
        }
        const more = count - end + this.top;
        const rest = if (more > 0) { quiet(`  ${more} more`); } else { null; };

        return (
            <Column>
                {lines}
                {aside(this.drawn.below, " ")}
                {rest}
            </Column>
        );
    }
}

function aside(block, mark) {
    return if (block == "") { null; } else { <Row gap={1}>{mark}{block}</Row>; };
}

class Viewport extends App {
    top = 0;
    width;
    height;
    private lines = [];
    private text = "";
    private hasBar;
    private numbers;

    constructor(text = "", options = {}) {
        expectOptions("new Viewport()", options, { width: "size", height: "size", bar: "boolean", numbers: "boolean" });
        this.numbers = options.numbers ?? false;
        this.width = options.width ?? width();
        this.height = options.height ?? 12;
        this.hasBar = options.bar ?? true;
        this.change(text);
    }

    get last() { return math.max(0, this.lines.length() - this.height); }
    get share() { return if (this.last == 0) { 1; } else { this.top / this.last; }; }

    change(text) {
        this.text = text;
        const room = this.width - if (this.hasBar) { 2; } else { 0; };
        this.lines = if (this.numbers) { this.numbered(text, room); } else { wrap(text, math.max(1, room)).split("\n"); };
        this.go(this.top);
    }

    private numbered(text, room) {
        const all = text.split("\n");
        const wide = `${all.length()}`.length();
        const lines = [];
        for (let place, line in all) {
            const parts = wrap(line, math.max(1, room - wide - 3)).split("\n");
            for (let index, part in parts) {
                const number = if (index == 0) { `${place + 1}`; } else { ""; };
                lines.push(quiet(number.padStart(wide, " ") + " │ ") + part);
            }
        }

        return lines;
    }

    resize(width, height) {
        this.width = width;
        this.height = height;
        this.change(this.text);
    }

    go(line) { this.top = math.max(0, math.min(line, this.last)); }

    key(key) {
        switch (key) {
            case "up", "k" { this.go(this.top - 1); }
            case "down", "j", "enter" { this.go(this.top + 1); }
            case "pageUp" { this.go(this.top - this.height); }
            case "pageDown", " " { this.go(this.top + this.height); }
            case "ctrl+u" { this.go(this.top - math.floor(this.height / 2)); }
            case "ctrl+d" { this.go(this.top + math.floor(this.height / 2)); }
            case "home" { this.go(0); }
            case "end" { this.go(this.last); }
        }
    }

    mouse(event) {
        if (event.action == "scroll") { this.go(this.top + if (event.button == "up") { -3; } else { 3; }); }
    }

    view() {
        const end = math.min(this.lines.length(), this.top + this.height);
        const shown = this.lines.slice(this.top, end).join("\n");
        if (!this.hasBar) { return style({ width: this.width, height: this.height })(shown); }
        const text = style({ width: math.max(1, this.width - 2), height: this.height })(shown);

        return (
            <Row gap={1}>
                {text}
                {this.bar()}
            </Row>
        );
    }

    private bar() {
        const count = this.lines.length();
        if (count <= this.height) { return null; }
        const size = math.max(1, math.round(this.height * this.height / count));
        const start = math.round((this.height - size) * this.share);
        const lines = [];
        for (let line in 0..<this.height) {
            lines.push(if (line >= start and line < start + size) { accent("┃"); } else { quiet("│"); });
        }

        return lines.join("\n");
    }
}

class Pages extends App {
    at = 0;
    private all;
    private size;
    private isCounted;

    constructor(items, options = {}) {
        expect("new Pages()", items, "list");
        expectOptions("new Pages()", options, { size: "size", numbers: "boolean" });
        this.all = items;
        this.size = options.size ?? 10;
        this.isCounted = options.numbers ?? false;
    }

    get count() { return math.max(1, math.ceil(this.all.length() / this.size)); }

    get items() {
        const start = this.at * this.size;

        return this.all.slice(start, math.min(this.all.length(), start + this.size));
    }

    change(items) {
        expect("pages.change()", items, "list");
        this.all = items;
        this.go(this.at);
    }

    go(page) { this.at = math.max(0, math.min(page, this.count - 1)); }

    key(key) {
        switch (key) {
            case "left", "pageUp" { this.go(this.at - 1); }
            case "right", "pageDown" { this.go(this.at + 1); }
            case "home" { this.go(0); }
            case "end" { this.go(this.count - 1); }
        }
    }

    view() {
        if (this.isCounted) { return `${this.at + 1}/${this.count}`; }
        const dots = [];
        for (let page in 0..<this.count) { dots.push(if (page == this.at) { accent("●"); } else { quiet("○"); }); }

        return dots.join(" ");
    }
}

class Tabs extends App {
    at = 0;
    names;
    private width;
    private color;

    constructor(names, options = {}) {
        expect("new Tabs()", names, "list");
        expectOptions("new Tabs()", options, { width: "size", color: "color" });
        this.names = names;
        this.width = options.width;
        this.color = options.color ?? "magenta";
    }

    get name() { return this.names[this.at]; }

    key(key) {
        const count = math.max(1, this.names.length());
        switch (key) {
            case "left", "shift+tab" { this.at = (this.at + count - 1) % count; }
            case "right", "tab" { this.at = (this.at + 1) % count; }
        }
    }

    // The tabs, and `page` in a window that hangs from them.
    view(page = null) {
        const edge = borders().rounded;
        const tab = { borderColor: this.color, padding: [0, 1] };
        const closed = style({ ...tab, border: { ...edge, bottomLeft: "┴", bottomRight: "┴" } });
        const open = style({ ...tab, bold: true, border: { ...edge, bottom: " ", bottomLeft: "┘", bottomRight: "└" } });
        const draw = (name, place) => if (place == this.at) { open(name); } else { closed(name); };
        const all = <Row>{this.names.map(draw)}</Row>;
        const rest = math.max(1, (this.width ?? width()) - measure(all) - 1);
        const line = style({ color: this.color });
        const [start, end] = if (page == null) { ["─", "─"]; } else { ["╭", "╮"]; };
        const tabs = (
            <Row align="bottom">
                {line(start)}
                {all}
                {line("─".repeat(rest - 1) + end)}
            </Row>
        );
        if (page == null) { return tabs; }
        const { left, right, bottom, bottomLeft, bottomRight } = edge;
        const sides = { left: left, right: right, bottom: bottom, bottomLeft: bottomLeft, bottomRight: bottomRight };
        const pane = style({ width: measure(tabs), padding: [0, 1], borderColor: this.color, border: sides });

        return (
            <Column>
                {tabs}
                {pane(page)}
            </Column>
        );
    }
}

class FilePicker extends App {
    // The file that was picked, with its folder.
    file = null;
    folder;
    private endings;
    private hidden;
    private list;
    private problem = null;

    constructor(options = {}) {
        expectOptions("new FilePicker()", options, { folder: "string", endings: "list", hidden: "boolean", height: "size" });
        this.endings = options.endings ?? [];
        this.hidden = options.hidden ?? false;
        this.list = new List([""], { height: options.height ?? 10, search: true, draw: (item, isHere) => this.name(item, isHere) });
        this.show(folderAt(options.folder ?? ".", ""));
    }

    private open(inside) {
        try {
            this.show(folderAt(this.folder, inside));
        } catch (error) {
            this.problem = error.message;
        }
    }

    private show(found) {
        this.problem = null;
        const last = this.folder;
        this.folder = found.path;
        const items = found.items.filter((item) => {
            if (!this.hidden and item.name.startsWith(".")) { return false; }

            return item.isFolder or this.endings.isEmpty() or this.endings.some((ending) => item.name.endsWith(ending));
        });
        this.list.key("escape");
        this.list.change([{ name: "..", isFolder: true, path: null }, ...items]);
        // Going back up, it stands where it came from.
        this.list.go(math.max(0, items.findIndex((item) => item.path == last) + 1));
    }

    key(key) {
        const item = this.list.item;
        if (key == "enter" and item != null and !item.isFolder) {
            this.file = item.path;
            this.quit(this.file);
        } else if ((key == "enter" or key == "right") and item != null and item.isFolder) {
            this.open(item.name);
        } else if (key == "left" or key == "backspace" and this.list.words == "") {
            this.open("..");
        } else if (key == "escape" and this.list.words == "") {
            this.quit(null);
        } else {
            this.list.key(key);
        }
    }

    paste(text) { this.list.paste(text); }
    mouse(event) { this.list.mouse(event); }

    private name(item, isHere) {
        const name = if (item.isFolder) { `${item.name}/`; } else { item.name; };

        return if (isHere) { accent(name); } else if (item.isFolder) { folderName(name); } else { name; };
    }

    view() {
        return (
            <Column>
                {quiet(this.folder)}
                {this.list}
                {if (this.problem != null) { wrong(this.problem); }}
            </Column>
        );
    }
}

const folderName = style({ color: "blue" });

class TextArea extends App {
    width;
    height;
    placeholder;
    isFocused = true;
    private lines = [""];
    // The line and the place in it where the cursor is.
    private line = 0;
    private at = 0;
    private top = 0;
    private numbers;
    // How many lines it has at least and at most, if it grows with its text.
    private least = null;
    private most = null;

    constructor(options = {}) {
        expectOptions("new TextArea()", options, {
            text: "string",
            placeholder: "string",
            width: "size",
            height: "size",
            numbers: "boolean",
            grow: "size",
            isFocused: "boolean",
        });
        this.isFocused = options.isFocused ?? true;
        this.width = options.width ?? math.min(60, width());
        this.height = options.height ?? 6;
        this.placeholder = options.placeholder ?? "";
        this.numbers = options.numbers ?? false;
        if (options.grow != null) {
            this.least = this.height;
            this.most = math.max(options.grow, this.height);
        }
        this.change(options.text ?? "");
    }

    get text() { return this.lines.join("\n"); }
    // The line and the column that the cursor is in, counted from zero.
    get row() { return this.line; }
    get column() { return this.at; }

    change(text) {
        this.lines = text.split("\n");
        this.line = this.lines.length() - 1;
        this.at = this.lines.last().length();
    }

    write(text) {
        const now = this.lines[this.line];
        const parts = text.split("\n");
        const rest = now.slice(this.at, now.length());
        const start = now.slice(0, this.at);
        this.at = parts.last().length() + if (parts.length() == 1) { this.at; } else { 0; };
        parts[0] = start + parts[0];
        parts[parts.length() - 1] = parts.last() + rest;
        this.lines = [...this.lines.slice(0, this.line), ...parts, ...this.lines.slice(this.line + 1, this.lines.length())];
        this.line += parts.length() - 1;
    }

    paste(text) { this.write(text); }

    key(key) {
        const now = this.lines[this.line];
        const end = now.length();
        const last = this.lines.length() - 1;
        switch (key) {
            case "enter" { this.write("\n"); }
            case "tab" { this.write("    "); }
            case "up" { this.move(-1); }
            case "down" { this.move(1); }
            case "pageUp" { this.move(-this.height); }
            case "pageDown" { this.move(this.height); }
            case "ctrl+home" { this.line = 0; this.at = 0; }
            case "ctrl+end" { this.line = last; this.at = this.lines[last].length(); }
            case "left" {
                if (this.at == 0 and this.line > 0) {
                    this.line -= 1;
                    this.at = this.lines[this.line].length();
                } else {
                    this.at = math.max(0, this.at - 1);
                }
            }
            case "right" {
                if (this.at == end and this.line < last) {
                    this.line += 1;
                    this.at = 0;
                } else {
                    this.at = math.min(end, this.at + 1);
                }
            }
            case "backspace", "ctrl+h" { if (this.at == 0) { this.join(this.line - 1); } else { this.edit(key); } }
            case "delete", "ctrl+d" { if (this.at == end) { this.join(this.line); } else { this.edit(key); } }
            default { this.edit(key); }
        }
    }

    // Within one line it is a field like any other.
    private edit(key) {
        const field = new TextField({ text: this.lines[this.line] });
        field.cursor = this.at;
        field.key(key);
        this.lines[this.line] = field.text;
        this.at = field.cursor;
    }

    private join(line) {
        if (line < 0 or line + 1 >= this.lines.length()) { return; }
        this.line = line;
        this.at = this.lines[line].length();
        this.lines[line] += this.lines[line + 1];
        this.lines.removeAt(line + 1);
    }

    // The lines as they are seen: which one each is from, and where in it.
    private seen() {
        const room = math.max(1, this.width - this.margin - 1);
        const seen = [];
        for (let place, line in this.lines) {
            const starts = breaks(line, room);
            for (let index, start in starts) {
                seen.push({ line: place, start: start, end: starts[index + 1] ?? line.length(), isLast: index == starts.length() - 1 });
            }
        }

        return seen;
    }

    private get margin() { return if (this.numbers) { `${this.lines.length()}`.length() + 1; } else { 0; }; }

    private rowOf(seen) {
        return seen.findIndex((part) => part.line == this.line and part.start <= this.at and (this.at < part.end or part.isLast));
    }

    private move(by) {
        const seen = this.seen();
        const row = this.rowOf(seen);
        const next = math.max(0, math.min(row + by, seen.length() - 1));
        const column = this.at - seen[row].start;
        const part = seen[next];
        this.line = part.line;
        const last = if (part.isLast) { part.end; } else { part.end - 1; };
        this.at = if (next == row) {
            if (by < 0) { 0; } else { this.lines[this.line].length(); }
        } else {
            math.min(last, part.start + column);
        };
    }

    view() {
        if (this.most != null) { this.height = math.max(this.least, math.min(this.most, this.seen().length())); }
        const block = style({ width: this.width, height: this.height });
        if (this.text == "" and this.placeholder != "") {
            return block(new TextField({ placeholder: this.placeholder, isFocused: this.isFocused }).view());
        }
        const seen = this.seen();
        const now = this.rowOf(seen);
        this.top = math.min(follow(this.top, now, this.height), math.max(0, seen.length() - this.height));
        const end = math.min(seen.length(), this.top + this.height);
        const lines = [];
        for (let place in this.top..<end) {
            const part = seen[place];
            const line = this.lines[part.line];
            const number = if (part.start == 0) { `${part.line + 1}`; } else { ""; };
            const margin = if (this.numbers) { quiet(number.padStart(this.margin - 1, " ") + " "); } else { ""; };
            const text = if (place == now and this.isFocused) {
                withCursor(line.slice(part.start, part.end), this.at - part.start);
            } else {
                line.slice(part.start, part.end);
            };
            lines.push(margin + text);
        }

        return block(lines.join("\n"));
    }
}

// Keys and what they do, for people who don't know yet.
function keyHelp(keys, options = {}) {
    expect("keyHelp()", keys, "map");
    expectOptions("keyHelp()", options, { full: "boolean", width: "size" });
    const all = [];
    for (let key, words in keys) { all.push([strong(key), words]); }
    if (options.full ?? false) {
        const wide = math.max(0, ...all.map((pair) => measure(pair[0])));

        return all.map((pair) => pair[0] + " ".repeat(wide - measure(pair[0]) + 2) + quiet(pair[1])).join("\n");
    }
    const line = all.map((pair) => `${pair[0]} ${quiet(pair[1])}`).join(quiet(" • "));

    return truncate(line, options.width ?? width());
}

function cube(number) { return number * number * number; }

// How far something is after a part of its time, if it does not go evenly.
const eases = {
    linear: (part) => part,
    in: (part) => cube(part),
    out: (part) => 1 - cube(1 - part),
    inOut: (part) => if (part < 0.5) { 4 * cube(part); } else { 1 - 4 * cube(1 - part); },
    spring: null,
};

// A number on its way to another. What it is now depends on nothing but the time, so it is as
// fast on a slow terminal as on a quick one.
class Motion extends App {
    private origin;
    private target;
    private speed = 0;
    private since = seconds();
    private time;
    private ease;

    constructor(value = 0, options = {}) {
        expect("new Motion()", value, "number");
        expectOptions("new Motion()", options, { time: "amount", ease: eases.keys() });
        this.origin = value;
        this.target = value;
        this.time = (options.time ?? 400) / 1000;
        this.ease = options.ease ?? "inOut";
    }

    get goal() { return this.target; }
    get isMoving() { return this.origin != this.target and seconds() - this.since < this.time; }

    get value() {
        if (this.isMoving) { later(16); }

        return this.now()[0];
    }

    // Goes on from where it is now.
    to(target) {
        expect("motion.to()", target, "number");
        const [value, speed] = this.now();
        this.origin = value;
        this.speed = speed;
        this.target = target;
        this.since = seconds();
    }

    jump(value) {
        expect("motion.jump()", value, "number");
        this.origin = value;
        this.target = value;
        this.speed = 0;
    }

    // Where it is and how fast it goes.
    private now() {
        if (!this.isMoving) { return [this.target, 0]; }
        const past = seconds() - this.since;
        const way = this.origin - this.target;
        const ease = eases[this.ease];
        if (ease != null) { return [this.target + way * (1 - ease(past / this.time)), 0]; }
        // A weight on a spring that swings a little too far, and rests when its time is over.
        const slow = 5 / this.time;
        const swing = slow * 1.5;
        const more = (this.speed + slow * way) / swing;
        const [left, sine, cosine] = [math.exp(-slow * past), math.sin(swing * past), math.cos(swing * past)];

        return [
            this.target + left * (way * cosine + more * sine),
            left * ((more * swing - slow * way) * cosine - (way * swing + slow * more) * sine),
        ];
    }

    view() { return `${this.value}`; }
}

parts.TextField = TextField;
parts.TextArea = TextArea;
parts.Spinner = Spinner;
parts.Stopwatch = Stopwatch;
parts.Timer = Timer;
parts.List = List;
parts.Table = Table;
parts.Viewport = Viewport;
parts.Pages = Pages;
parts.Tabs = Tabs;
parts.FilePicker = FilePicker;
parts.Motion = Motion;
parts.keyHelp = keyHelp;
