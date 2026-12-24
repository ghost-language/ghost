let player = { "x": 5, "y": 5 };
let grid = { "width": 40, "height": 20 };

class Game {
    constructor() {
        //
    }

    draw() {
        for (let i = 1; i <= grid.height; i = i + 1) {
            for (let j = 1; j <= grid.width; j = j + 1) {
                if (i == player.y and j == player.x) {
                    console.write("@");
                } else {
                    console.write(".");
                }
            }

            console.newLine();
        }
    }

    update() {
        let input = console.read();

        if (input == "w") {
            player.y = player.y - 1;
        } else if (input == "s") {
            player.y = player.y + 1;
        } else if (input == "a") {
            player.x = player.x - 1;
        } else if (input == "d") {
            player.x = player.x + 1;
        }
    }

    run() {
        while (true) {
            console.clear();

            this.draw();
            this.update();
        }
    }
}

let game = new Game();
game.run();
