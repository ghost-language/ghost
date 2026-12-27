import { abort, Response, redirect } from "ghost:http";
import { Entry } from "../entry";
import { Book } from "../views/book";

export class Entries {
    static index(request) { return (<Book entries={Entry.every()} />); }

    static show(request, id) {
        const entry = Entry.find(id) ?? abort(404, "Nobody has written that yet.");

        return (<Book entries={[entry]} />);
    }

    static store(request) {
        const { name = "", text = "" } = request.form();
        if (name.trim() == "" or text.trim() == "") {
            const page = <Book entries={Entry.every()} name={name} text={text} isMissing />;

            return new Response(page, { status: 422 });
        }
        Entry.add(name.trim(), text.trim());

        return redirect("/");
    }
}
