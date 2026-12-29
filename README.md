# PlainLeaf

A fast, native Markdown editor for Linux, macOS and Windows, written in Rust.

- **Four layouts**: Source, Split, Preview and Visual. Visual edits formatted
  text directly and shows Markdown syntax only around the caret.
- **Your text stays yours**: saving changes only what you edited.
- **Rich blocks**: tables, task lists, callouts, footnotes, collapsible
  sections, highlighted code, Mermaid diagrams and LaTeX math, all drawn without
  a browser.
- **Unsaved work is safe**: a recovery copy is written every second and
  restored after a crash.
- **Private**: images from the web load only if you allow it.

PlainLeaf is young. It is developed and used on Linux. On macOS and Windows,
automated tests launch the app, but nobody has tried it by hand yet.
On Intel Macs that covers macOS 15 only: on the macOS 26 test machine the
window never opened, and we don't know yet if real Macs are affected.

## Install

PlainLeaf is one file. The commands below download it and put it on your `PATH`.
All downloads are on the
[Releases](https://github.com/ekiourk/plainleaf/releases) page.

### Linux

```sh
mkdir -p ~/.local/bin
curl -fsSL https://github.com/ekiourk/plainleaf/releases/download/v0.1.0/plainleaf-linux-x64.tar.gz |
  tar -xz -C ~/.local/bin --strip-components=1 plainleaf-linux-x64/plainleaf
```

This needs an x86-64 PC with glibc 2.39 or newer, such as Ubuntu 24.04,
Debian 13 or Fedora 40. If the `plainleaf` command isn't found, add
`~/.local/bin` to your `PATH`.

### macOS

For Apple silicon. On an Intel Mac, replace `apple-silicon` with `intel` in both
places:

```sh
sudo mkdir -p /usr/local/bin
curl -fsSL https://github.com/ekiourk/plainleaf/releases/download/v0.1.0/plainleaf-macos-apple-silicon.tar.gz |
  sudo tar -xzo -C /usr/local/bin --strip-components=1 plainleaf-macos-apple-silicon/plainleaf
```

The app isn't signed. If you download it with a browser instead, macOS blocks the
first start until you allow it in System Settings, under Privacy & Security.

### Windows

Download
[plainleaf-windows-x64.zip](https://github.com/ekiourk/plainleaf/releases/download/v0.1.0/plainleaf-windows-x64.zip),
unpack it and open `plainleaf.exe`. The app isn't signed, so Windows may warn
you. Choose "More info", then "Run anyway".

### Start and remove

Run `plainleaf`, or `plainleaf notes.md` to open a file. To update, install the
new version the same way. To remove PlainLeaf, delete the `plainleaf` file.

## Build

Install [Rust](https://rustup.rs), then:

```sh
cargo run --release -p plainleaf -- notes.md
```

Linux also needs these packages (Debian and Ubuntu names):

```sh
sudo apt install build-essential clang cmake libwayland-dev libxkbcommon-x11-dev \
  libfontconfig-dev libfreetype-dev libvulkan-dev libx11-xcb-dev libssl-dev
```

## Shortcuts

Use Command instead of Ctrl on macOS. You can change most shortcuts in the
settings (Ctrl+,). These are the usual ones:

| Keys | Action |
| --- | --- |
| Ctrl+1, 2, 3, 4 | Source, Split, Preview, Visual |
| Ctrl+N, O, S, W | New, open, save, close tab |
| Ctrl+Shift+T | Reopen the closed tab |
| Ctrl+F, Ctrl+Alt+F | Find, replace |
| Ctrl+B, I, E, K | Bold, italic, code, link |
| Ctrl+Alt+1, 2, 3 | Headings |
| Ctrl+Shift+7, 8, 9 | Numbered list, bullet list, task list |
| `/` on an empty line | Insert a block |
| Ctrl+click in Visual, click in Preview | Open a link, enlarge a picture or diagram |
| Wheel, or Ctrl+Plus, Minus, 0 | Zoom an enlarged picture |

## How it is built

| Crate | Contents |
| --- | --- |
| `plainleaf-core` | Text, undo, display blocks, and the traits for replaceable parts |
| `plainleaf-markdown` | Markdown parser, using comrak |
| `plainleaf-render` | Code colors, diagrams, math and HTML export |
| `plainleaf-app` | Editing commands, files, recovery, search, settings |
| `plainleaf-gpui` | The window, using GPUI |
| `plainleaf` | The program. Chooses the parts |

To swap a part, implement its trait and change one line in
`crates/plainleaf/src/main.rs`:

| Trait | Job |
| --- | --- |
| `Parser` | Turns text into display blocks. May parse incrementally |
| `Highlighter` | Finds tokens in code |
| `FigureRenderer` | Draws diagrams and math as SVG |
| `Exporter` | Writes a document as HTML |

`plainleaf-core` has a `contract` feature with checks that every `Parser` must
pass. No crate but `plainleaf-gpui` knows about GPUI, so another interface can
use the rest unchanged.

## Test

```sh
cargo test --workspace
```

To check by eye, open [samples/markdown-features.md](samples/markdown-features.md).

## Release

`packaging/pack.sh` puts the built app in an archive, with a menu entry on Linux
and as an app bundle on macOS.

Set `version` in `Cargo.toml`, run `cargo check`, commit both `Cargo.toml` and
`Cargo.lock`, then push a tag with the same version, such as `v0.1.0`. If all
checks pass, GitHub publishes the apps as a pre-release. Then put the new version
in the download links under [Install](#install).

## License

[MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), as you prefer. The bundled
Inter and JetBrains Mono fonts use the
[SIL Open Font License](crates/gpui/assets/fonts).

PlainLeaf was inspired by [FullBleed](https://github.com/afomera/fullbleed) and
shares no code with it.
