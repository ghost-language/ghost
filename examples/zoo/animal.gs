export class Animal {
    function constructor(breed = "bear") {
        this.breed = breed;
    }

    function speak() {
        console.log("> %s roars.".format(this.breed));
    }
}