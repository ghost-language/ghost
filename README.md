# The Ghost Programming Language

[![Test](https://github.com/ghost-language/ghost/actions/workflows/test.yml/badge.svg)](https://github.com/ghost-language/ghost/actions/workflows/test.yml)

Ghost is a small, object-oriented, embeddable toy scripting language. While object-oriented, Ghost also supports procedural and functional programming styles as well.

Ghost is dynamically typed, runs by a tree-walking interpreter, and has automatic memory management thanks to its implementation through the Go programming language.

## Status

> Currently in beta, vetting out the language and seeing how it feels writing/running. Major changes are still possible at this stage.

## Documentation

You will find robust, user friendly, and updated documentation on our [website](https://ghostlang.org/docs).

## Versioning

We use [SemVer](http://semver.org/) for versioning. For the versions available, see the [tags on this repository](https://github.com/ghost-language/ghost/tags).

## Installation

### macOS and Linux

```
curl -fsSL https://github.com/ghost-language/ghost/raw/HEAD/install.sh | sh
```

This puts the latest release in `~/.ghost/bin` and says how to add that to your
`PATH`. Run it again to update. Set `GHOST_VERSION` to install a particular
version, or `GHOST_HOME` to use another folder. To uninstall, delete `~/.ghost`.

Ghost is moving from Go to Rust, and to a better language on the way. That is what
versions from `1.0.0-beta.4` on are. Until it is done they are pre-releases, only for
macOS, which have to be asked for:

```
curl -fsSL https://github.com/ghost-language/ghost/raw/HEAD/install.sh | GHOST_VERSION=1.0.0-beta.4 sh
```

[A tour of Ghost](docs/tour.md) shows the whole language on one page, and
[the reference](docs/reference) has every module and what each kind of value can do.

`ghost fmt` writes programs in one style: see [Formatting](docs/formatting.md).
`ghost check` finds mistakes without running them: see [Checking](docs/checking.md).
`ghost test` runs tests: see [Testing](docs/testing.md).
Parameters, fields and results can have types: see [Types](docs/types.md).
`async` functions wait while others go on: see [Waiting](docs/waiting.md).
Layouts and pages are written as tags: see [Tags](docs/tags.md).
Programs draw boxes, tables and more: see [In the terminal](docs/terminal.md).
They ask questions and fill the whole screen: see [Questions and apps](docs/apps.md) and
[Parts of apps](docs/parts.md).

`ghost convert` rewrites programs for older versions. It changes the files, so commit
them first.

If you installed Ghost with Homebrew, remove that one first: the tap no longer
gets new versions.

```
$ brew uninstall ghost
```

### Windows

Download the archive for your computer from [releases](https://github.com/ghost-language/ghost/releases) and put `ghost.exe` in a folder that is in your `PATH`.

### Go Install

If you have Go installed, you may use `go install` for a version from before the move
to Rust:

```
go install ghostlang.org/x/ghost
```

### Direct Download

You may download the compiled binaries for your platform from our GitHub [releases](https://github.com/ghost-language/ghost/releases) page.

## Development

- To build and execute Ghost, run `make`.
- To build Ghost, run `make build`.
- To execute tests, run `make test`.

```
$  git clone git@github.com:ghost-language/ghost.git
$  cd ghost
$  make
   Ghost (x.x)
   Press Ctrl + C to exit

>>
```

## CLI

You can execute code written in Ghost in various ways using the CLI.

### REPL

Ghost includes a simple REPL to write and execute Ghost code directly in your terminal. To enter the REPL environment, run `ghost` on its own:

```
$  ghost
   Ghost (x.x)
   Press Ctrl + C to exit

>>
```

### Executing Files

To execute a Ghost source file (`.gs`), pass either the relative or absolute path of the file to `ghost`. The source file will be executed and then exit back to the terminal.

```
$  ghost examples/fib.gs
   34
$
```

### Interactive Mode

Interactive mode allows you to execute a Ghost source file, and then immediately jump into a REPL session with the state of the source file still intact. To enter interactive mode, pass the `-i` option to `ghost`. `ghost --help` lists everything else.

```
$  ghost -i examples/fib.gs
   34
>> fibThree(9)
   34
>>
```

## Releasing

Ghost is hosted and distributed through GitHub. Publishing a release on GitHub
triggers the `Release` workflow, which builds Ghost for macOS on both processors,
tries each archive on a Mac, and attaches them to the release if both pass.
`install.sh` finds them there, by their names and `checksums.txt`. Other systems come
back with 1.0; until then, build Ghost there with `cargo build --release`.

1. Update the version in `Cargo.toml` so it matches the tag you are about to
   create, and run `cargo build` for `Cargo.lock`. The release workflow refuses to
   publish if the two disagree:

   ```toml
   [workspace.package]
   version = "x.y.z"
   ```

2. Merge that change, then create and push the tag:

   ```
   $ git tag -a vx.y.z -m "Release description"
   $ git push origin vx.y.z
   ```

3. Publish a release for the tag on GitHub, writing whatever notes you want.
   Publishing is what starts the workflow - a draft release does not. Mark it as a
   pre-release if `install.sh` should not install it for everyone.

If that fails, run the `Release` workflow by hand from the Actions tab, with the tag.
It adds the archives to a release that exists. Without a tag it is a dry run, which
publishes nothing and attaches the archives to the run.
