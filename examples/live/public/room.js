const list = document.querySelector("ul");
const form = document.querySelector("form");

new EventSource("/news").addEventListener("said", (news) => {
    const line = document.createElement("li");
    line.textContent = JSON.parse(news.data).text;
    list.append(line);
});

form.addEventListener("submit", (event) => {
    event.preventDefault();
    fetch("/", { method: "POST", body: new FormData(form) });
    form.reset();
});
