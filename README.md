# Ghost

[![Test](https://github.com/ghost-language/ghost/actions/workflows/test.yml/badge.svg)](https://github.com/ghost-language/ghost/actions/workflows/test.yml)

Ghost is a small, fast scripting language that is a joy to read and write. It runs scripts, web servers and apps in
the terminal by itself, and it is made to live inside of other programs, such as games.

```ghost
import { Route, listen } from "ghost:http";

enum Mood { Calm, Restless, Gone }

class Spirit {
    constructor(readonly name: string, readonly mood: Mood = Mood.Calm) {}

    get title() { return `${this.name}, who is ${this.mood.name.toLowerCase()}`; }
}

const spirits = [new Spirit("Wisp"), new Spirit("Ada", Mood.Restless)];

Route.get("/", request => (
    <ul>
        {spirits.map(spirit => <li>{spirit.title}</li>)}
    </ul>
));

console.log(listen(8000).url);
```

- **Familiar.** Classes, `let` and `const`, arrow functions, `async` and `await`, and tags read as they do in JavaScript
  and TypeScript, with traits from PHP. Types are optional, and hold while a program runs.
- **Complete.** The standard library has files, processes, dates, JSON, CSV and TOML, a web server and `fetch()`, tests, and
  all that a beautiful program for the terminal needs.
- **Helpful.** Reports say what went wrong, what the values were, and what would fix it. `ghost check` finds mistakes
  without running anything, `ghost fmt` writes every program in one style, and `ghost test` runs tests.
- **Fast.** Programs are compiled to bytecode and take about as long as they do in Lua. Memory is tidied in steps that are too
  small to notice in a game.

## Installation

> **1.0 is not released yet.** Until it is, `install.sh` installs 1.0.0-beta.3 from August, which is the older
> implementation and runs none of the programs shown here. Build Ghost [from source](#from-source) to try what this page
> describes.

### macOS and Linux

```
curl -fsSL https://github.com/ghost-language/ghost/raw/HEAD/install.sh | sh
```

This puts the latest release in `~/.ghost/bin` and says how to add that to your
`PATH`. Run it again to update. Set `GHOST_VERSION` to install a particular
version, or `GHOST_HOME` to use another folder. To uninstall, delete `~/.ghost`.

If you installed Ghost with Homebrew, remove that one first with `brew uninstall ghost`: the tap no longer
gets new versions.

### Windows

Download the archive for your computer from [releases](https://github.com/ghost-language/ghost/releases) and put
`ghost.exe` in a folder that is in your `PATH`.

### From source

```
cargo install --git https://github.com/ghost-language/ghost ghost-cli
```

## Using it

```
ghost                      start the prompt
ghost hello.gs             run a program
ghost -i hello.gs          run it, and go on from there in the prompt
ghost check                find mistakes in the programs of a folder
ghost fmt                  format them
ghost test                 run their tests
ghost convert old.gs       turn a program from before 1.0 into one of today
```

`ghost --help` has the rest.

## Learning it

[A tour of Ghost](docs/tour.md) shows the whole language on one page, and [the reference](docs/reference) has every
module and what each kind of value can do. There is more on [our website](https://ghostlang.org/docs), and
about one thing at a time:

| The language | The library | The tools |
|---|---|---|
| [Classes](docs/classes.md) and [enums](docs/enums.md) | [Web servers](docs/web.md) and [HTML](docs/html.md) | [Checking](docs/checking.md) |
| [Types](docs/types.md) | [In the terminal](docs/terminal.md) | [Formatting](docs/formatting.md) |
| [Errors](docs/errors.md) | [Questions and apps](docs/apps.md), and [their parts](docs/parts.md) | [Testing](docs/testing.md) |
| [Waiting](docs/waiting.md) and [generators](docs/generators.md) | [Commands](docs/commands.md) | [Embedding Ghost](docs/embedding.md) |
| [Tags](docs/tags.md) and [short forms](docs/short-forms.md) | [Other programs](docs/process.md) | |

[Coming from before 1.0](docs/upgrading.md) says what older programs need, and `examples/` has programs to read and run.
[The specification](SPEC.md) says exactly what everything does.

## Embedding

```rust
use ghost_lang::Interpreter;

let mut ghost = Interpreter::new(std::io::stdout());
ghost.run("hello.gs", "console.log(\"hello\");").unwrap();
```

[Embedding Ghost](docs/embedding.md) shows how to call functions of a program, and how to give it modules and classes.

## Versions

Versions follow [SemVer](https://semver.org). What a program of 1.0 does stays as it is through the whole `1.x` line.

## Development

Ghost is written in Rust.

```
make            # build and start the prompt
make test       # the tests, and the programs in conformance/
make check      # all that has to be right before a change goes in
make bench      # compare with Lua, if there is one
```

### Releasing

Publishing a release on GitHub starts the `Release` workflow. It builds Ghost for each system, tries every archive on
that system, and attaches them to the release if those with 64 bits pass. GitHub doesn't always have a Mac with an Apple
processor to try one on, and the release doesn't wait for that. `install.sh` finds the archives there, by their names and
`checksums.txt`.

1. Update the version in `Cargo.toml` and run `cargo build` for `Cargo.lock`. Merge that
   change. The workflow refuses to publish if the tag and this version disagree.
2. Draft a new release on GitHub. Choose the branch, and type the tag, such as `v1.2.3`:
   GitHub makes it once the release is published. Write whatever notes you want.
3. Publish it, which is what starts the workflow. A draft does not. Mark it as a pre-release
   if `install.sh` should not install it for everyone.

If that fails, run the `Release` workflow by hand from the Actions tab, with the tag.
It adds the archives to a release that exists. Without a tag it is a dry run, which
publishes nothing and attaches the archives to the run.
