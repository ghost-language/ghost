// Keeps notes in a file: ghost notes.gs add "Buy milk" --tag home
import "ghost:os";
import "ghost:file";
import "ghost:json";
import "ghost:path";
import { style, Command } from "ghost:terminal";

const place = path.join(os.folder, "notes.json");
const Tag = style({ color: "teal" });

function load() { return if (file.exists(place)) { json.decode(file.read(place)); } else { []; }; }

function save(notes) { file.write(place, json.encode(notes)); }

Command.add(
    "add {text: What it says} {--t|tag=misc: What it is about} {--pin: Keeps it at the top}",
    "Writes a note",
    ({ text, tag, pin }) => {
        const note = { text, tag };
        save(if (pin) { [note, ...load()]; } else { [...load(), note]; });
        console.log("Saved.");
    },
);

Command.add("list {--tag=: Only those about this}", "Shows all notes", ({ tag }) => {
    for (let index, note in load()) {
        if (tag == null or tag == note.tag) { console.log(index + 1, note.text, <Tag>{note.tag}</Tag>); }
    }
});

Command.add("remove {number: As `list` shows it}", "Takes a note away", ({ number }) => {
    const notes = load();
    const others = notes.filter((_note, at) => `${at + 1}` != number);
    if (others.length() == notes.length()) { Command.fail(`there is no note ${number}`); }
    save(others);
});

await Command.run({ version: "1.0.0", about: "Keeps notes, and forgets none." });
