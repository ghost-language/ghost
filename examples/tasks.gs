// A list of things to do, to be used in a terminal: ghost examples/tasks.gs

import "ghost:math";
import { App, Box, Row, run, style, Column, confirm, TextField } from "ghost:terminal";

const Title = style({ color: "pink", bold: true });
const Quiet = style({ dim: true });
const Done = style({ dim: true, strike: true });
const Here = style({ color: "pink" });

class Task {
    isDone = false;

    constructor(public name) {}

    toString() {
        return if (this.isDone) { <Row>◉ <Done>{this.name}</Done></Row>; } else { `◯ ${this.name}`; };
    }
}

class Tasks extends App {
    tasks = [new Task("Try the arrow keys"), new Task("Write something and press enter")];
    at = 0;
    field = new TextField({ placeholder: "something new" });

    get left() {
        return this.tasks.filter((task) => !task.isDone).length();
    }

    async key(key) {
        const last = this.tasks.length() - 1;
        switch (key) {
            case "up" { this.at = math.max(0, this.at - 1); }
            case "down" { this.at = math.min(last, this.at + 1); }
            case "tab" { if (last >= 0) { this.tasks[this.at].isDone = !this.tasks[this.at].isDone; } }
            case "enter" { this.add(); }
            case "escape" { await this.leave(); }
            default { this.field.key(key); }
        }
    }

    paste(text) {
        this.field.paste(text);
    }

    add() {
        if (this.field.text.trim() == "") { return; }
        this.tasks.push(new Task(this.field.text.trim()));
        this.at = this.tasks.length() - 1;
        this.field.change("");
    }

    async leave() {
        if (this.left == 0 or await confirm(`${this.left} left to do. Leave?`)) {
            this.quit(this.left);
        }
    }

    view() {
        return (
            <Column>
                <Box title={<Title>Tasks</Title>} width={40}>
                    <Column>
                        {this.tasks.map((task, place) => (
                            <Row gap={1}>
                                <Here>{place == this.at ? "›" : " "}</Here>
                                {task}
                            </Row>
                        ))}
                    </Column>
                    {" "}
                    <Row gap={1}>
                        <Here>+</Here>
                        {this.field}
                    </Row>
                </Box>
                <Quiet>{"  "}tab: done   enter: add   escape: leave</Quiet>
            </Column>
        );
    }
}

const left = await run(new Tasks());

console.log(if (left == 0) { "All done!"; } else { `${left} left for tomorrow.`; });
