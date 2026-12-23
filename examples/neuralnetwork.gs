// A 2-4-1 neural network learning XOR, in Ghost alone: the forward pass, the
// loss, and backpropagation are all whole-matrix expressions.
//
// All four samples are trained at once. The bias is a single row added to a
// matrix of four, which works because shapes line up from the right and the
// row stretches down the batch.

import "ghost:math";
import "ghost:random";

math.randomSeed(7);

function sigmoid(z) { return 1 / (1 + math.exp(z * -1)); }
function sigmoidSlope(a) { return a * (1 - a); }

function randomMatrix(rows, columns) {
    let m = [];
    for (let row = 0; row < rows; row++) {
        let values = [];
        for (let column = 0; column < columns; column++) { values.push(random.random() - 0.5); }
        m.push(values);
    }
    return m;
}

// Summing down the batch is a dot product against a row of ones.
function columnSums(m, rows) { return math.dot(math.ones(rows), m); }

let inputs = [[0, 0], [0, 1], [1, 0], [1, 1]];
let targets = [[0], [1], [1], [0]];

let batch = 4;
let rate = 0.5;

let weights1 = randomMatrix(2, 4);
let bias1 = math.zeros(4);
let weights2 = randomMatrix(4, 1);
let bias2 = math.zeros(1);

for (let epoch = 0; epoch < 4000; epoch++) {
    // Forward, all four samples at once.
    let hidden = sigmoid(math.dot(inputs, weights1) + bias1);
    let output = sigmoid(math.dot(hidden, weights2) + bias2);

    // Gradients.
    let error = output - targets;
    let delta2 = error * sigmoidSlope(output);
    let delta1 = math.dot(delta2, math.transpose(weights2)) * sigmoidSlope(hidden);

    // Backward.
    weights2 -= math.dot(math.transpose(hidden), delta2) * rate;
    bias2 -= columnSums(delta2, batch) * rate;
    weights1 -= math.dot(math.transpose(inputs), delta1) * rate;
    bias1 -= columnSums(delta1, batch) * rate;

    if (epoch % 1000 == 0) {
        console.log("epoch " + epoch.toString() + "  loss " + math.round(math.sum(error * error), 5).toString());
    }
}

console.log("");
let hidden = sigmoid(math.dot(inputs, weights1) + bias1);
let output = sigmoid(math.dot(hidden, weights2) + bias2);

for (let i = 0; i < 4; i++) {
    console.log(inputs[i].toString() + " -> " + math.round(output[i][0], 3).toString() + "  (want " + targets[i][0].toString() + ")");
}
