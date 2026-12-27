const canvas = document.querySelector("canvas");
const pen = canvas.getContext("2d");
const count = document.querySelector("b");
const lines = [];
let socket;
let last = null;

function draw({ color, points: [x, y, toX, toY] }) {
    pen.strokeStyle = color;
    pen.beginPath();
    pen.moveTo(x, y);
    pen.lineTo(toX, toY);
    pen.stroke();
}

function fit() {
    const scale = window.devicePixelRatio;
    canvas.width = innerWidth * scale;
    canvas.height = innerHeight * scale;
    pen.scale(scale, scale);
    pen.lineWidth = 4;
    pen.lineCap = "round";
    lines.forEach(draw);
}

function join() {
    socket = new WebSocket("/lines");
    socket.onmessage = ({ data }) => {
        const news = JSON.parse(data);
        if (news.people) { count.textContent = news.people; }
        for (const line of news.lines ?? []) {
            lines.push(line);
            draw(line);
        }
    };
    // The server may only have been started again.
    socket.onclose = () => setTimeout(join, 1000);
}

canvas.addEventListener("pointerdown", (event) => { last = event; });
canvas.addEventListener("pointermove", (event) => {
    if (last == null || event.buttons == 0) { return; }
    const points = [last.clientX, last.clientY, event.clientX, event.clientY].map(Math.round);
    if (socket.readyState == WebSocket.OPEN) { socket.send(JSON.stringify(points)); }
    last = event;
});
addEventListener("resize", fit);

fit();
join();
