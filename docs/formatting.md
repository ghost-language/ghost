# Formatting

`ghost fmt` writes programs in one style, so that nobody has to think about it.

```
ghost fmt main.gs src
```

It rewrites the files it is given, and every `.gs` file in a folder. A file that can't
be read as a program is reported and left alone. What a program does never changes: the
formatter checks its own work before it writes anything.

## What it does

```
let total=0;for(let i=0;i<3;i++){total+=i}
let ada={name:'Ada',langs:[ 'ghost','rust' ]};
```

becomes

```ghost
let total = 0;
for (let i = 0; i < 3; i++) { total += i; }
let ada = { name: "Ada", langs: ["ghost", "rust"] };
```

- A level is four spaces.
- Strings have double quotes, unless there is one inside.
- Every statement ends with `;`. The answer of a block on one line does not need one:
  `if (ready) { "go" } else { "wait" }`.
- A list, a map or a call whose closing bracket has a line of its own has a `,` before it.
- There is at most one empty line in a row, and none where a block begins or ends.
- Comments at the ends of lines that follow each other stand below one another.

## Where lines end

That is up to you. The formatter never joins two lines or takes a long one apart, because
where a line ends often says something. It only begins a new line for a new statement, and
indents what goes on over several:

```ghost
let scores = [12, 40, 31];

let best = scores
    .filter(score => score > 20)
    .map(score => score * 2);

console.log(best); // [80, 62]
```

## Checking, and editors

`--check` changes nothing. It names the files that are not formatted and ends with 1 if
there are any, which is what a build server needs:

```
ghost fmt --check src
```

With `-` it reads a program from standard input and writes it to standard output, which
is what an editor needs:

```
ghost fmt -
```

There are no settings.
