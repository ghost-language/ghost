# Html

A piece of a page. Tags that begin with a small letter make it.

```ghost
const name = "<Ada>";
const greeting = <h1>Hello {name}</h1>;

console.log(greeting);       // <h1>Hello &lt;Ada&gt;</h1>
console.log(type(greeting)); // html
```

It is not a string, so what is HTML and what still has to be escaped can't be mixed up. Two are the same if
they are the same text.

### `new Html(html: string | Html)`

Text that is HTML already, and is put into a page as it is. Nothing that somebody else has written belongs here.

```ghost
console.log(<p>{new Html("<i>fine</i>")}</p>); // <p><i>fine</i></p>
```

### `toString(): string`

The text of it.
