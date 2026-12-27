// An app for people. With `-d`, or if nobody looks, it only says what it does.
import "ghost:os";
import "ghost:math";
import "ghost:timer";
import "ghost:random";
import { App, run, style, Spinner } from "ghost:terminal";

const help = style({ color: 241 });
const pictures = "🍦 🧋 🍡 🤠 👾 😭 🦊 🐯 🦆 🥨 🎏 🍔 🍒 🍥 🎮 📦 🦁 🐶 🐸 🍕 🥐 🧲 🚒 🥇 🏆 🌽".split(" ");

// Works for a while, and answers what came of it.
async function work() {
    const time = random.integer(100, 998);
    await timer.wait(time);

    return `${pictures[random.integer(0, pictures.length() - 1)]} Job finished in ${time}ms`;
}

class Jobs extends App {
    spinner = new Spinner({ color: 206 });
    results = [];

    async start() { while (this.isRunning) { this.results.push(await work()); } }
    key(key) { this.quit(); }

    view() {
        const count = this.results.length();
        const last = this.results.slice(math.max(0, count - 5), count);
        while (last.length() < 5) { last.unshift(".".repeat(24)); }

        return style({ margin: [1, 1] })(`${this.spinner.view()} Doing some work...\n\n${last.join("\n")}\n\n${help("Press any key to exit")}`);
    }
}

if (os.args().contains("-d")) {
    console.log("Starting work...");
    for (let count in 0..<5) { console.log(await work()); }
} else {
    await run(new Jobs());
}
