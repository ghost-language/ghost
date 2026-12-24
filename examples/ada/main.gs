import { Ada } from "ada";
import { therapist } from "modules/therapist";
import "ghost:ghost";

let version = "0.3";

console.log("=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=");
console.log("  Ada:   v%s".format(version));
console.log("  Ghost: v%s".format(ghost.version));
console.log();
console.log("  Ada is a rudimentary AI based on ELIZA.");
console.log("  Speak with Ada in plain English, and they will reply.");
console.log("=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=-=");
console.log();

let ada = new Ada();

ada.load(therapist);
ada.greet();

let text = console.read("> ");

while (text != null) {
    ada.respond(text);
    text = console.read("> ");
}
