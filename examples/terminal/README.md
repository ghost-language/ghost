# Examples for the terminal

The examples of [Lip Gloss](https://github.com/charmbracelet/lipgloss) and
[Bubble Tea](https://github.com/charmbracelet/bubbletea), written again in Ghost with `ghost:terminal`.
The originals are by Charmbracelet, Inc. What the examples show, and the texts and lists in `data/`, come from
there and are under the MIT licence in [`LICENSE`](LICENSE).

```bash
ghost examples/terminal/drawing/pokemon.gs
ghost examples/terminal/apps/clickable.gs
```

## Drawing

Programs that print something and end.

| Example | From Lip Gloss |
|---|---|
| `angles`, `bars` | `blending/linear-2d/standalone`, `blending/linear-1d/standalone` |
| `banana` | `color/standalone`, `compat/standalone` |
| `brightness` | `brightness` |
| `cards` | `canvas` |
| `cells`, `chess`, `languages`, `palette`, `pokemon` | `table/ansi`, `chess`, `languages`, `mindy`, `pokemon` |
| `documents`, `duck-duck-goose`, `everything-in-a-list`, `groceries`, `lists`, `roman` | `list/glow`, `duckduckgoose`, `sublist`, `grocery`, `simple`, `roman` |
| `contents`, `branches`, `files`, `groups`, `makeup`, `selection`, `toggle`, `vendors` | `tree/background`, `simple`, `files`, `rounded`, `makeup`, `selection`, `toggle`, `styles` |
| `styles` | `ssh`, without the server |
| `../gloss.gs` | `layout` |

## Apps

Programs that go on until somebody ends them. Those from Bubble Tea have the names they have there. From Lip
Gloss there are `angles`, `banana`, `bars` and `border`.

Some do a little less than the originals:

| Example | What is different |
|---|---|
| `autocomplete` | The names are written in it, and not asked from GitHub |
| `progress-download`, `package-manager` | Nothing is loaded. The package manager of the original only plays as well |
| `image` | Drawn with two spots in each letter, and not with the images that some terminals have |

These are not here:

| From Bubble Tea | Why |
|---|---|
| `http` | Ghost has no `fetch` yet |
| `exec` | Ghost can't start other programs yet |
| `capability`, `query-term` | An app can't ask the terminal questions of its own |
| `program-status`, `program-resume` | These tell a terminal about a program in ways that `ghost:terminal` does not have |
