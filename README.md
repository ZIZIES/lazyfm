# lazyfm
[![Built With Ratatui](https://img.shields.io/badge/Built_With_Ratatui-000?logo=ratatui&logoColor=fff)](https://ratatui.rs/)

a lazy tui file manager. no setup, no docs needed. type `lazyfm` in a directory and you're in it.

heads up: most of this was built with ai while i learn rust. code feedback is very welcome and appreciated from anybody. :)

![demo](demo.gif)

- **zero config.** just run it
- **card-style layout** instead of three crowded columns
- **file menu on enter.** open, edit, open with, rename, move to trash, copy, cut, new file/folder
- **keys always shown** at the bottom
- **pretty icons**, with a few themes (`i` to cycle, it remembers your pick)
- **filter as you type** (`/`) and **mark several files** (`space`) to copy/move/trash them at once
- **preview** of text files and folders on the right
- **trash** instead of deleting forever (that's still there, it just asks first)
- big copies run in the background with progress, so the ui doesn't freeze
- **tabs**, hidden file toggle, mouse scrolling

## install

```
cargo install lazyfm --locked
```

needs rust 1.88+. unix only (linux/macos), no windows.

no rust? starting with the next release there are prebuilt binaries on the [releases page](https://github.com/ZIZIES/lazyfm/releases) for linux (x86_64, arm64) and macos (intel, apple silicon). unpack one and put `lazyfm` somewhere on your `PATH`. the linux ones are static, so they run on any distro.

the default icons need a [nerd font](https://www.nerdfonts.com/) in your terminal. no nerd font? press `i` to switch to emoji or plain ascii icons.

## usage

```
lazyfm                 # start in the current folder
lazyfm ~/Downloads     # start somewhere else
lazyfm notes.txt       # open notes.txt's folder with it selected
lazyfm --help
```

## keys

| key | does |
|---|---|
| `j`/`k` or `↓`/`↑` | down/up |
| `h`/`l` or `←`/`→` | parent/enter (`backspace` goes up too) |
| `enter` | open a dir, or pop the file menu for a file |
| `m` | file menu for any entry: open, edit, open with, rename, move to trash, copy, cut, new file/folder, more (paste, delete forever). on `..` it's a folder menu (new file, new folder, paste) |
| `e` | edit the file in `$VISUAL` / `$EDITOR` |
| `/` | filter as you type. `enter` keeps the filter, `esc` clears it |
| `space` | mark/unmark. with marks, `m` acts on all of them |
| `esc` | clear the filter, then the marks |
| `g`/`G` (or `home`/`end`) | top/bottom |
| `ctrl-d` / `ctrl-u` (or `pgdn`/`pgup`) | page down/up |
| `tab` / `shift-tab` | jump between the places sidebar and the list |
| `n` (or `ctrl-t`) / `w` | new/close tab |
| `[` / `]` | previous/next tab |
| `.` | toggle hidden files |
| `i` | cycle icon theme |
| `r` | refresh |
| `q` (or `ctrl-c`) | quit |

the mouse wheel scrolls. `esc` closes a menu. delete forever asks you to confirm first.

terminal programs (nvim, vim, nano, micro, helix, less, ...) open right in the terminal and you come back to lazyfm when you quit them. gui apps open in their own window.

## cd to where you quit

a program can't change your shell's folder, but your shell can. this runs lazyfm and `cd`s to wherever you were when you quit:

bash / zsh (`~/.bashrc` or `~/.zshrc`):

```sh
lfm() {
    local tmp dir
    tmp="$(mktemp)"
    lazyfm --cwd-file="$tmp" "$@"
    dir="$(cat -- "$tmp")"
    rm -f -- "$tmp"
    if [ -n "$dir" ] && [ "$dir" != "$PWD" ]; then
        cd -- "$dir" || return
    fi
}
```

fish (`~/.config/fish/functions/lfm.fish`):

```fish
function lfm
    set -l tmp (mktemp)
    lazyfm --cwd-file=$tmp $argv
    set -l dir (cat $tmp)
    rm -f $tmp
    if test -n "$dir"; and test "$dir" != "$PWD"
        cd $dir
    end
end
```

then run `lfm` instead of `lazyfm`.

## what it remembers

nothing to configure, but the icon theme you pick with `i` is saved in `~/.local/state/lazyfm/icons` (or `$XDG_STATE_HOME/lazyfm/icons`). set `LAZYFM_ICONS=ascii`, `nerd` or `emoji` to override it.

## how it tells `.obj` files apart

`.obj` means two different things: a compiled object file or a wavefront 3d model. lazyfm reads the first 512 bytes. if there's a NUL byte in there it's treated as an object file, otherwise it's treated as a wavefront model, since those are plain text.

it's a heuristic, so a weird file (like UTF-16 text) could get the wrong icon.

## license

apache-2.0
