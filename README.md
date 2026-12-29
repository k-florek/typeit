# TypeIt

A digital typewriter. Every key you press leaves its own impression on the
page, with the worn type, fading ribbon and crooked letters of a real machine.
What you see on the screen is exactly what you print.

![TypeIt with a typed letter and the Type Settings panel open](docs/window.png)

TypeIt is a small program written in Rust. Its fonts are built in, and it never
uses the fonts installed on your computer.

## Features

- **A real sheet of paper.** The window shows the whole page at the size you
  choose: Letter, Legal, A4, A5, half letter or your own, upright or sideways,
  with your margins, line spacing and paper colour.
- **Typewriter controls.** Move the carriage anywhere on the page and type
  there, including over what is already typed. Lines can return by themselves
  or lock at the margin until you press Enter.
- **Simulated key strikes.** Flaws come from the machine, so they repeat the
  way real ones do. See [Type effects](#type-effects).
- **Saved exactly.** A `.typeit` file keeps the position and look of every
  character, so a reopened page is identical.
- **Printing.** Print with the system dialog, or save a PDF or PNG images at
  300 dpi. On Windows and macOS, printing opens the page in your PDF viewer.
- **Undo and redo** for everything you type or erase.

## Build and run

Install [Rust](https://rustup.rs), version 1.95 or newer, then run this in the
project folder:

```sh
cargo run --release
```

To open a document straight away:

```sh
cargo run --release -- letter.typeit
```

The finished program is `target/release/typeit`. It is a single file that you
can copy anywhere. Run the tests with `cargo test`.

## Keys

| Key | Does |
| --- | --- |
| Arrows | Move one space or line without typing; type there to overstrike |
| Shift + arrows | Move half a space or half a line |
| Ctrl + arrows | Move one point |
| Click / Alt + click | Move the carriage to the nearest space / to that exact spot |
| Enter, Tab | Carriage return; next tab stop (every five spaces) |
| Backspace | Step back and lift off what was typed there |
| Delete | Lift off what is under the carriage |
| Home, End, Ctrl + Home | Left margin; end of the typing; top of the page |
| Page Up, Page Down, Ctrl + Enter | Previous page; next page; start a new page |
| Ctrl + S, Shift + Ctrl + S, O, N, P, Q | Save, save as, load, new, print, quit |
| Ctrl + Z, Shift + Ctrl + Z, V | Undo, redo, paste |
| Ctrl + plus, minus, 0 | Zoom in, zoom out, whole page |

On a Mac, use Command instead of Ctrl.

## Type effects

![The same paragraph with the Light, Medium and Heavy presets](docs/presets.png)

Open **Type Settings** and start from Light, Medium or Heavy. Then adjust any
layer:

| Layer | Settings | What it does |
| --- | --- | --- |
| Key wear | Worn type, clogged type | Damage that belongs to a key, so every "e" shares it |
| Strike pressure | Pressure, unevenness | Light strikes print thin and broken, hard ones fat |
| Ribbon | Dryness, fading, cloth weave | Ink that runs low, recovers and shows the cloth |
| Ink on paper | Paper roughness, bleed | Ink that misses hollows and creeps along fibres |
| Misalignment | Bent keys, wobble | Letters that sit high, low or crooked |

Each new document gets its own machine, with its own worn and bent keys.

### Your own presets

Type a name in Type Settings and press **Save preset** to keep the current
sliders for every document. It appears at once and is there the next time you
start TypeIt, with no rebuilding. Presets are stored in:

- Linux: `~/.config/typeit/presets.json`
- macOS: `~/Library/Application Support/typeit/presets.json`
- Windows: `%APPDATA%\typeit\presets.json`

## Fonts

![A sample of each font](docs/fonts.png)

Choose a font under **Font**. It applies to what you type next, so one page can
mix several.

- [Courier Prime](https://github.com/quoteunquoteapps/CourierPrime), the default
- [Cutive Mono](https://github.com/googlefonts/cutivemono)
- [IBM Plex Mono](https://github.com/IBM/plex)
- [TT2020](https://github.com/ctrlcctrlv/TT2020), in its clean Base style, since
  TypeIt adds the wear itself

All four are under the SIL Open Font License. The license texts are beside the
font files in `fonts/` and in the program, under **Font**.

### Adding a font

Make a folder for it under `fonts/`, put its `.ttf` or `.otf` file and its
license as a `.txt` file inside, and rebuild. The file name is the name shown in
the program. Fonts are compiled in; system fonts are never used.

## Releases

Publishing a GitHub release builds the program for Windows, Linux and macOS and
attaches the builds to it (`.github/workflows/release.yml`). They are not signed
by a registered developer, so Windows and macOS warn before the first start.

Each download also has a copy of `LICENSE` and a `licenses` folder with the
license texts of the fonts and of the Rust libraries in the program, which the
action collects anew for every release. It stops if there is no `LICENSE` file, or
if a library has a license that is not listed in `about.toml`.

## Code

- `src/doc.rs`: the document, typing and carriage movement, undo, file format
- `src/strike.rs`: one simulated key strike: key wear, pressure, ribbon, ink on
  paper and misalignment (replaces the effects in `context/effects.md`)
- `src/render.rs`, `src/noise.rs`: composing the sheet; noise functions
- `src/export.rs`: PDF, PNG and the system print dialog
- `src/presets.rs`: the user's saved presets
- `src/app.rs`: the window
