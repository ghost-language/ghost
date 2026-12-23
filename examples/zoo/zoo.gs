import { Lion, Parrot, Speaker } from "./animal";
import { Person } from "./person";

export class Zoo {
    private residents = [new Lion("Leo"), new Parrot("Polly")];

    get size() { return this.residents.length(); }

    visit() {
        for (let resident in this.residents.concat([new Person()])) {
            if (resident is Parrot) { resident.hear("hello"); }
            if (resident is Speaker) { resident.speak(); }
        }
    }
}
