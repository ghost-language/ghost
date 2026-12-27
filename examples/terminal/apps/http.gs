// Asks a server how it is, and ends once it has answered.
import { fetch } from "ghost:http";
import { App, run } from "ghost:terminal";

const address = "https://charm.sh/";

class Check extends App {
    status = null;
    problem = null;

    async start() {
        try {
            const answer = await fetch(address, { timeout: 10_000 });
            this.status = answer.status;
            this.quit();
        } catch (error) {
            this.problem = error.message;
        }
    }

    key(key) {
        if (key == "q" or key == "escape") { this.quit(); }
    }

    view() {
        const outcome = this.problem ?? this.status ?? "";

        return `Checking ${address}... ${outcome}`;
    }
}

await run(new Check());
