let t = 0;
for (let i = 0; i < 10000000; i++) t = t + Math.sin(i * 0.01);
console.log(Math.floor(t * 1000));
