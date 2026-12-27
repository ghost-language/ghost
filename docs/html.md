# Pages of HTML

A tag that begins with a small letter is an element of HTML. What it makes is `Html`, ready to be sent to a
browser:

```ghost
const player = { name: "Ada", lives: 3 };

console.log(<p class="player">{player.name} has {player.lives} lives.</p>);
// <p class="player">Ada has 3 lives.</p>
```

[Tags](tags.md) says how tags are written. Here is what is different about these.

## What is put in is escaped

Whatever stands in braces is shown as it is, and never becomes a part of the page:

```ghost
const name = "<script>alert(1)</script>";

console.log(<b title={name}>{name}</b>);
// <b title="&lt;script&gt;alert(1)&lt;/script&gt;">&lt;script&gt;alert(1)&lt;/script&gt;</b>
```

So nobody can put a program into your page by choosing a strange name. An address that would run one, as
`javascript:…` does, leads nowhere when it comes from a value: `unsafe:` is put before it.

`new Html(text)` is for text that is HTML already, and that you know to be harmless:

```ghost
console.log(<p>{new Html("<i>fine</i>")}</p>); // <p><i>fine</i></p>
```

## A layout is a function

A tag with a capital calls a function, as always. So a part of a page is a function, and a layout is one that takes
`children`:

```ghost
function Page({ title, children }) {
    return (
        <html lang="en">
            <head><title>{title}</title></head>
            <body>{children}</body>
        </html>
    );
}

function Towers({ towers }) {
    return (
        <Page title="Towers">
            {if (towers.isEmpty()) { <p>There are none.</p> }}
            <ul>{towers.map(tower => <li>{tower}</li>)}</ul>
        </Page>
    );
}

console.log(<Towers towers={["Arrow", "Frost"]} />);
// <!DOCTYPE html>
// <html lang="en"><head><title>Towers</title></head>
// <body><ul><li>Arrow</li>
// <li>Frost</li></ul></body></html>
```

`<html>` begins with its `<!DOCTYPE html>` by itself.

## Attributes

They have the names that they have in HTML: `class`, `for`, `tabindex`.

| Written | On the page |
|---|---|
| `width={20}` | `width="20"` |
| `disabled` or `disabled={true}` | `disabled` |
| `disabled={false}` or `title={null}` | nothing |
| `class={["card", if (isNew) { "new" }]}` | `class="card new"`, or `class="card"` |
| `style={{ color: "red", "margin-top": "1em" }}` | `style="color: red; margin-top: 1em"` |
| `data-id={7}` | `data-id="7"` |
| `{...more}` | all that a map has |

## Scripts and styles

What stands in braces in a `<script>` becomes JavaScript, which is how a page hands values to its program:

```ghost
const towers = [{ name: "Arrow" }];

console.log(<script>const towers = {towers};</script>);
// <script>const towers = [{"name":"Arrow"}];</script>
```

## Mistakes

An element that HTML doesn't have is an error, so a misspelled one is found before a browser hides it:

```
name error: HTML has no element `<diw>`
 --> main.gs:1:14
  |
1 | console.log(<diw />);
  |              ^^^
  |
  = help: did you mean `div`?
```

Names with a `-`, such as `<tower-card>`, are yours: browsers let a page define those itself.

How a page is sent is in [On the web](web.md).
