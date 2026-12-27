// What a program can be told to do. How that is read is in `commands.rs`.

let works = [];

class Command {
    static add(signature: string, about: string, work: function) {
        add(signature, about);
        works.push(work);
    }

    static async run(options: map = {}) {
        const [place, given] = find(options);
        const work = works[place];

        return await work(given);
    }

    static fail(message: string) { fail(message); }
}

const parts = { Command };
