import "ghost:random";

export class Ada {
    knowledge = [];
    reflections = {};

    constructor() {
        this.reflections = {
            "am": "are",
            "was": "were",
            "i": "you",
            "i'd": "you would",
            "i've": "you have",
            "i'll": "you will",
            "my": "your",
            "are": "am",
            "you've": "I have",
            "you'll": "I will",
            "you're": "I am",
            "your": "my",
            "yours": "mine",
            "you": "I",
            "me": "you",
        };
    }

    greet() {
        this.respond("hello");
    }

    load(module) {
        this.knowledge = module;

        return this;
    }

    respond(input) {
        let foundMatch = false;

        // Without the full stop, which would end up in the middle of an answer.
        let said = input.toLowerCase().replace(new Pattern("[.!]+$"), "");

        // Loop through the knowledge base
        for (let knowledge in this.knowledge) {
            if (said.matches(knowledge.pattern) and foundMatch == false) {
                foundMatch = true;
                let matches = said.groups(knowledge.pattern) ?? [];
                let last = knowledge.responses.length() - 1;
                let response = knowledge.responses[random.integer(0, last)];

                for (let index, match in matches) {
                    response = response.replace("{%s}".format(index + 1), this.reflect(match));
                }

                console.log("== %s".format(response));
            }
        }
    }

    /**
     * Reflect on the user's input.
     */
    reflect(input) {
        let words = input.split(" ");

        for (let index, word in words) {
            if (this.reflections[word]) {
                words[index] = this.reflections[word];
            }
        }

        return words.join(" ");
    }
}
