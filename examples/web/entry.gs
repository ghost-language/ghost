export class Entry {
    // The newest comes first. They are kept for as long as the program runs.
    private static all = [];
    readonly id;

    constructor(readonly name: string, readonly text: string) {
        this.id = Entry.all.length() + 1;
    }

    toJson() { return { id: this.id, name: this.name, text: this.text }; }

    static every(): list { return this.all; }
    static find(id) { return this.all.find(entry => entry.id.toString() == id); }
    static add(name, text) { this.all.unshift(new Entry(name, text)); }
}

Entry.add("Ada", "The first program was written for a machine that nobody had built.");
Entry.add("Grace", "Found a moth in the relay. Taped it into the log.");
