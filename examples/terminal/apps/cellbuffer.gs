// A ring that follows the mouse as if it hung from a spring.
import "ghost:math";
import "ghost:terminal";
import { App, run } from "ghost:terminal";

const speed = 7.5;
const damping = 0.15;
const [wide, high] = [16, 8];

// A number that swings to where it goes. `Motion` does this too, but starts anew for each goal.
class Spring {
    value = 0;
    goal;
    private speed = 0;

    constructor(goal) { this.goal = goal; }

    step(time) {
        this.speed += ((this.goal - this.value) * speed * speed - this.speed * 2 * damping * speed) * time;
        this.value += this.speed * time;
    }
}

class Ring extends App {
    x = new Spring(terminal.width / 2);
    y = new Spring(terminal.height / 2);

    start() {
        this.every(16, () => {
            this.x.step(0.016);
            this.y.step(0.016);
        });
    }

    key(key) { this.quit(); }

    mouse(event) {
        this.x.goal = event.column;
        this.y.goal = event.row;
    }

    view() {
        const lines = (0..<terminal.height).map(() => " ".repeat(terminal.width).split(""));
        for (let step in 0..<120) {
            const angle = step / 60 * math.pi;
            const row = math.round(this.y.value + math.sin(angle) * high);
            const column = math.round(this.x.value + math.cos(angle) * wide);
            if (row >= 0 and row < terminal.height and column >= 0 and column < terminal.width) { lines[row][column] = "*"; }
        }

        return lines.map((line) => line.join("")).join("\n");
    }
}

await run(new Ring(), { fullScreen: true, mouse: true });
