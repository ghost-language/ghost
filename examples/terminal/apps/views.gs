// First a choice, and then what comes of it.
import "ghost:math";
import { App, run, meter, style } from "ghost:terminal";

const keyword = style({ color: 211 });
const quiet = style({ color: 241 });
const number = style({ color: 79 });
const checked = style({ color: 212 });

const plans = {
    "Plant carrots": `Carrot planting?\n\nCool, we'll need ${keyword("libgarden")} and ${keyword("vegeutils")}...`,
    "Go to the market": `A trip to the market?\n\nOkay, then we should install ${keyword("marketkit")} and ${keyword("libshopping")}...`,
    "Read something": `Reading time?\n\nOkay, cool, then we’ll need a library. Yes, an ${keyword("actual library")}.`,
    "See friends": `It’s always good to see friends.\n\nFetching ${keyword("social-skills")} and ${keyword("conversationutils")}...`,
};

// Falls, and bounces less each time.
function bounce(part) {
    for (let [from_, size] in [[0, 1], [0.545, 0.5], [0.818, 0.25], [0.954, 0.125]]) {
        const middle = from_ + if (from_ == 0) { 0; } else { size * 0.364; };
        const past = part - middle;
        const height = 1 - size * size + 7.5625 * past * past;
        if (height <= 1) { return height; }
    }

    return 1;
}

class Plans extends App {
    at = 0;
    isChosen = false;
    left = 10;
    frame = 0;

    get share() { return math.max(0, math.min(1, bounce(this.frame / 100))); }
    get isLoaded() { return this.frame >= 100; }

    start() {
        this.every(1000, () => {
            if (this.isChosen and !this.isLoaded) { return; }
            if (this.left == 0) { return this.quit(); }
            this.left -= 1;
        });
        this.every(16, () => {
            if (!this.isChosen or this.isLoaded) { return; }
            this.frame += 1;
            if (this.isLoaded) { this.left = 3; }
        });
    }

    key(key) {
        switch (key) {
            case "q", "escape" { this.quit(); }
            case "down", "j" { this.at = math.min(3, this.at + 1); }
            case "up", "k" { this.at = math.max(0, this.at - 1); }
            case "enter" { this.isChosen = true; }
        }
    }

    view() { return style({ margin: [1, 2] })(if (this.isChosen) { this.chosen(); } else { this.choices(); }); }

    private choices() {
        const boxes = plans.keys().map((name, place) => if (place == this.at) { checked(`[x] ${name}`); } else { `[ ] ${name}`; });
        const help = ["j/k, up/down: select", "enter: choose", "q, esc: quit"].join(" • ");

        return `What to do today?\n\n${boxes.join("\n")}\n\nProgram quits in ${number(this.left)} seconds\n\n${quiet(help)}`;
    }

    private chosen() {
        const label = if (this.isLoaded) { `Downloaded. Exiting in ${number(this.left)} seconds...`; } else { "Downloading..."; };

        return `${plans.values()[this.at]}\n\n${label}\n${meter(this.share, { width: 76, color: ["#b14fff", "#00ffa3"] })}`;
    }
}

await run(new Plans());
console.log("\n  See you later!\n");
