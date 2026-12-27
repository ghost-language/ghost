// WIP: not complete

import "ghost:ghost";
import "ghost:random";

class Ada {
    knowledge = [];

    reflections = {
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

    load(knowledge) {
        this.knowledge = knowledge;

        return this;
    }

    respond(text = "") {
        console.log("responding to: " + text + "...");
        let foundMatch = false;

        // Without the full stop, which would end up in the middle of an answer.
        let said = text.toLowerCase().replace(new Pattern("[.!]+$"), "");

        // Loop through our collected knowledge base.
        for (let knowledge in this.knowledge) {
            if (said.matches(knowledge.pattern) and foundMatch == false) {
                foundMatch = true;
                let matches = said.groups(knowledge.pattern) ?? [];
                let last = knowledge.responses.length() - 1;
                let response = knowledge.responses[random.integer(0, last)];

                for (let index, match in matches) {
                    response = response.replace(`{${index + 1}}`, this.reflect(match));
                }

                console.log("== " + response);
            }
        }
    }

    reflect(text) {
        let words = text.split(" ");

        for (let index, word in words) {
            if (this.reflections[word]) {
                words[index] = this.reflections[word];
            }
        }

        return words.join(" ");
    }
}

let version = "0.3";

console.log("=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=");
console.log("  Ada:   v" + version);
console.log("  Ghost: v" + ghost.version);
console.log();
console.log("  Ada is a rudimentary AI based on ELIZA.");
console.log("  Speak with Ada in plain English, and they will reply.");
console.log("=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=");
console.log();

let ada = new Ada();

ada.load([
    {
        "pattern": "hello",
        "responses": ["Hello... I'm glad you could drop by today."],
    },
]).respond("Hello, Ada");

// ada.respond()
