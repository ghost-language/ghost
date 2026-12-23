import Animal from "animal";
import Person from "person";

export class Zoo {
    function visit() {
        let lion = Animal("Lion");
        let visitor = Person();

        lion.speak();
        visitor.speak();
    }
}