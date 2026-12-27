// Every address there is, and what answers it.

import { Route } from "ghost:http";
import { Entries } from "../controllers/entries";
import { Entry } from "../entry";
import { Problem } from "../views/problem";

Route.get("/", Entries.index);
Route.resource("/entries", Entries);
Route.files("/", "public");

Route.group({ prefix: "/api" }, () => {
    Route.get("/entries", () => Entry.every());
});

Route.error((request, error) => {
    if (request.accepts("text/html")) { return (<Problem message={error.message} />); }
});
