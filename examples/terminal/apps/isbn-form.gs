// Two fields that say at once what is wrong with them.
import { App, run, style, Column, TextField } from "ghost:terminal";

const Label = style({ color: "#ff985a" });
const Next = style({ color: "#8c8c9e" });
const Right = style({ color: "#12c78f" });
const Wrong = style({ color: "#ff388b" });
const banned = ["very", "bad", "words", "that", "should", "not", "appear", "in", "book", "titles"];

function isbnProblem(text) {
    const digits = text.split("-").join("");
    if (digits.length() != 13) { return "ISBN is of wrong length"; }
    if (!digits.split("").every((digit) => "0123456789".contains(digit))) { return "ISBN contains invalid characters"; }
    if (!digits.startsWith("978") and !digits.startsWith("979")) { return "ISBN has invalid GS1 prefix"; }
    let sum = 0;
    for (let place, digit in digits.split("")) {
        sum += digit.toNumber() * if (place % 2 == 0) { 1; } else { 3; };
    }

    return if (sum % 10 == 0) { null; } else { "ISBN has invalid check digit"; };
}

function titleProblem(text) {
    if (text.trim() == "") { return "Book title is empty"; }
    const word = banned.find((word) => text.contains(word));

    return if (word == null) { null; } else { `Book title contains banned word "${word}"`; };
}

// A field with its name, and what there is to say about it.
function Field({ name, field, problem, praise }) {
    return (
        <Column>
            <Label>{name}</Label>
            {field}
            {if (field.text == "") { " "; } else if (problem == null) { <Right>{praise}</Right>; } else { <Wrong>{problem}</Wrong>; }}
        </Column>
    );
}

class BookForm extends App {
    isbn = new TextField({ placeholder: "978-X-XXX-XXXXX-X", limit: 17, width: 30 });
    title = new TextField({ placeholder: "Title", limit: 100, isFocused: false });

    get canFind() { return isbnProblem(this.isbn.text) == null and titleProblem(this.title.text) == null; }

    key(key) {
        switch (key) {
            case "escape" { this.quit(); }
            case "enter" { if (this.canFind) { this.quit([this.isbn.text, this.title.text]); } }
            case "up", "down", "tab" {
                this.isbn.isFocused = !this.isbn.isFocused;
                this.title.isFocused = !this.title.isFocused;
            }
            default { if (this.isbn.isFocused) { this.isbn.key(key); } else { this.title.key(key); } }
        }
    }

    view() {
        const { isbn, title } = this;

        return (
            <Column gap={1}>
                Search book:
                <Field name="ISBN" field={isbn} problem={isbnProblem(isbn.text)} praise="Valid ISBN" />
                <Field name="Title" field={title} problem={titleProblem(title.text)} praise="Valid title" />
                <Next>{this.canFind ? "Find ->" : " "}</Next>
            </Column>
        );
    }
}

await run(new BookForm());
