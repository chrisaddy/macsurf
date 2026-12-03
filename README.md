# surfer

surfer is a fast, private, keyboard web browser for macOS. It started as a
port of [surf](https://surf.suckless.org), the simple browser from
suckless, and keeps its design: no browser chrome, and keys and settings in
plain files. It is written in Rust, on Cocoa and WKWebView through the
[objc2](https://github.com/madsmtm/objc2) bindings.

- In place of tabs, a window has buffers, as in vim with `:set hidden`: the
  window shows one page, and the other pages stay loaded out of view.
- One fuzzy menu (Cmd-o) finds buffers, read-later pages, bookmarks,
  history, new addresses and web searches.
- It blocks ads and trackers (EasyList and EasyPrivacy), upgrades http to
  https, takes tracking parameters out of links, and keeps its files for
  your user only. A private buffer (Cmd-Shift-e) keeps nothing on disk.
- Cmd-, shows all the keys.

## Install

Open Terminal (in Applications, Utilities), paste this line, and press
Return:

```sh
curl -fsSL https://raw.githubusercontent.com/chrisaddy/surfer/main/install.sh | sh
```

The script puts surfer.app in /Applications. Open it from there, from
Launchpad or with Spotlight. You need macOS 14 or later. On a Mac that is
not Apple silicon, the script builds surfer from source (see below).

surfer looks for a new version once a day. When there is one, it asks you,
installs it and opens again; you do not need Terminal for that. To stop
the check, put `update_check = false` in `~/.surfer/config.toml`.

Options of the script: `--cli` also puts the `surfer` command in your
path, `--source` builds from source, `--version v1.0.0` installs a given
release.

## Speed

`bench/run.sh` loads 8 sites in surfer and in Google Chrome, cold (no
cache), 3 times, and compares the medians. One run on an Apple silicon Mac
(December 2026), as the geometric mean of Chrome / surfer over the sites:

| Measure              | surfer, blocking on | surfer, blocking off |
|----------------------|---------------------|----------------------|
| First paint          | 1.9x faster         | 2.3x faster          |
| Page ready (DOMContentLoaded) | 1.2x faster | 1.4x faster         |
| Load event           | 1.2x faster         | 1.2x faster          |
| Requests             | 31% fewer           | about the same       |

On sites with many ads the difference is largest; Wikipedia is the
exception, as its load event waits for a cross-site login check. The
numbers change with the network and the sites; run the benchmark on your
own Mac with `make && bench/run.sh`.

## Build from source

You need macOS 14 or later, Rust 1.85 or later (`cargo`) and the Xcode
command line tools (`xcode-select --install`).

```sh
make && make install      # surfer.app in /Applications
sudo make install-cli     # the surfer command in /usr/local/bin
```

The first build copies `config.def.rs` to `config.rs`. Edit `config.rs`
and build again to change the keys, the mouse buttons and the per-site
rules. For the other settings, use `~/.surfer/config.toml` (see below); it
needs no new build.

## Source

| File             | Contents                                         |
|------------------|--------------------------------------------------|
| `config.def.rs`  | The default configuration: settings, keys, buttons |
| `src/main.rs`    | Command line, application, menu bar, key and mouse events |
| `src/client.rs`  | One window: its buffers and the go menu          |
| `src/buffer.rs`  | One page: the web view and its delegates         |
| `src/menu.rs`    | The rows of the go menu and their ranking        |
| `src/store.rs`   | The bookmarks and history files                  |
| `src/help.rs`    | The keys and help window (Cmd-,)                 |
| `src/actions.rs` | The functions that keys and buttons call         |
| `src/types.rs`   | The types that the configuration uses            |
| `src/settings.rs`| `~/.surfer/config.toml` and web search             |
| `config.example.toml` | All the settings of `~/.surfer/config.toml`, with notes |
| `build.rs`       | Copies the configuration and puts Info.plist in the binary |

## Use

```sh
surfer [-dDfFiIkKmMnNsStTv] [-C stylefile] [-r scriptfile] [-u useragent] [-z zoomlevel] [uri]
```

| Flag      | Effect                                   |
|-----------|------------------------------------------|
| `-d` `-D` | Dark mode off / on                       |
| `-f` `-F` | Fullscreen off / on                      |
| `-i` `-I` | Images off / on                          |
| `-k` `-K` | Kiosk mode off / on                      |
| `-m` `-M` | Site styles off / on                     |
| `-n` `-N` | Web inspector off / on                   |
| `-s` `-S` | JavaScript off / on                      |
| `-t` `-T` | Strict TLS off / on                      |
| `-C file` | Use this stylesheet for all sites        |
| `-r file` | Use this user script                     |
| `-u ua`   | Use this user agent                      |
| `-z zoom` | Start at this zoom level                 |
| `-v`      | Show the version                         |

The status bar at the bottom of the window shows the state:
`ISMTd:T 2/3 | title`. A capital letter means
that the feature is on: images, JavaScript, styles, strict TLS and dark
mode. After the colon, `T` means a trusted HTTPS page, `U` means an
untrusted or mixed page and `-` means no HTTPS.

## Hint mode

Cmd-n puts a label on each link, button and field in the view. Type a
label to click its element. The mode stays on after a click, and the
labels come back after a page load or a scroll, so you can browse with
the keyboard only. Cmd-n or Esc stops the mode. The status bar shows
`NAV` while the mode is on.

- Shift on the last letter opens a link in a new hidden buffer. A link
  with `target="_blank"` always opens in a new buffer.
- A text field gets the focus, and the mode stops, so that you can type.
- Backspace removes the last typed letter. Space and the arrow keys scroll.

`HINTCHARS` in `config.rs` sets the letters of the labels. The script
(`src/hints.js`) runs in a separate content world, so the page cannot see
it, and it works with JavaScript off.

## Settings: ~/.surfer/config.toml

Copy `config.example.toml` to `~/.surfer/config.toml` and set the values
that you want. Each value that the file does not set comes from
`config.rs`. Cmd-Shift-, reads the file again: the opacity changes at once,
and the other settings apply to the next page load or buffer.

```toml
opacity = 0.95
window_mode = "maximized"
homepage = "https://example.com"

[search]
default = "google"

[search.engines]
crates = "https://crates.io/search?q=%s"

[defaults]
dark_mode = true
```

The order of precedence, low to high: `config.rs`, `config.toml`, per-site
rules (`URIPARAMS` in `config.rs`), the command line, the toggle keys.

## Search

Cmd-/ opens the search prompt. In the go menu, text that is not an address
(`rust borrow checker`) also searches. Both use the default engine
(`[search] default`). A first word that is an engine name selects that
engine: `gh surfer` searches GitHub, `wiki rust` searches Wikipedia.
`config.rs` has google, ddg, gh and wiki; add more in `[search.engines]`.

## Window

The window has no title bar and no buttons (`borderless`), but it keeps the
rounded corners and the shadow of a macOS window. Resize it from its edges.
A new window fills the screen less the menu bar and the Dock
(`window_mode = "maximized"`); `"fullscreen"` uses macOS fullscreen and
`"window"` uses `window_size`. A status bar at the bottom (`statusbar`)
shows what a title bar would: the indicators, the buffer number, the link
under the mouse and the title. At its right end, as the workspaces of the
i3 bar, a box for each buffer shows its number; the buffer on the screen is
in the accent color.

A tiling window manager places windows itself. For example, AeroSpace puts
surfer in a tile next to the other windows of the workspace. To give surfer
a workspace of its own, or to let surfer place itself, add a rule for the app
id `dev.chrisaddy.surfer`:

```toml
[[on-window-detected]]
if.app-id = "dev.chrisaddy.surfer"
run = "move-node-to-workspace 2"   # or: run = "layout floating"
```

`opacity` sets the opacity of the window. Opt-Cmd-+ and Opt-Cmd-- change
it while you browse, from `min_opacity` to fully opaque, and Opt-Cmd-0 sets
it back. The opacity applies to the whole window, page text included,
because most web pages paint their own background.

## Buffers and the go menu

Cmd-o opens the go menu at the top of the window. Type to filter it. The
rows are:

| Mark | Row                                              |
|------|--------------------------------------------------|
| `●`  | An open buffer (`%` is the buffer on the screen) |
| `◆`  | A page on the read-later list                    |
| `★`  | A bookmark                                       |
| `○`  | A page from the history                          |
| `→`  | Go to the text as you typed it                   |

The rows are in groups, in this order:

1. Open buffers, the most recently shown first.
2. Read later, the oldest first.
3. Bookmarks.
4. History, by frecency: how often and how recently you opened the page.

Text filters each group with [frizbee](https://github.com/saghen/frizbee),
the fuzzy matcher of fff, which accepts small typos. In the bookmark and
history groups, the best match goes first. A typed address that no row
has, such as `news.ycombinator.com`, goes to the top.

| Key in the menu    | Action                                        |
|--------------------|-----------------------------------------------|
| Enter              | Open the selected row in this buffer          |
| Cmd-Enter          | Open the selected row in a new buffer         |
| Shift-Enter        | Go to the text as you typed it                |
| Up/Down, Ctrl-p/n  | Select a row                                  |
| Tab                | Put the uri of the selected row in the text   |
| Esc                | Close the menu                                |

The menu selects the first row that is not the buffer on the screen, so
Cmd-o Enter is the same as Cmd-^.

## Read later and the bookmarks page

Cmd-Shift-l puts the page on the read-later list, or takes it off when you
are done. Cmd-e opens the read-later page, `surfer://later`, which shows the
list, the oldest first. Cmd-s opens the bookmarks page, `surfer://bookmarks`,
the same page for the bookmarks. Each page opens in a buffer of its own:

| Key on the page | Action                                     |
|-----------------|--------------------------------------------|
| j, k, arrows    | Move through the list                      |
| g, G            | First, last                                |
| Enter, o, click | Open the page in this buffer               |
| O               | Open the page in a new background buffer   |
| d, x            | Done: take the page off the list           |
| u               | Undo the last done                         |
| /               | Filter the list; Esc clears the filter     |

Open an article, read it, and Cmd-h (back) shows the list again, up to
date. Opt-Cmd-l shows the same list in the go menu.

## Keys

MODKEY is Cmd. Cmd-c, Cmd-v, Cmd-x, Cmd-a, Cmd-z, Cmd-m and Cmd-q keep
their usual macOS meaning.

| Key               | Action                            |
|-------------------|-----------------------------------|
| Cmd-o             | Go menu: buffers, bookmarks, history, URI |
| Cmd-d             | Bookmark the page                 |
| Cmd-Shift-d       | Remove the bookmark of the page   |
| Cmd-Shift-l       | Read later: add the page, or remove it when you are done |
| Opt-Cmd-l         | The read-later list in the go menu, the oldest first |
| Cmd-e             | The read-later page (see Read later) |
| Cmd-s             | The bookmarks page (see Read later) |
| Cmd-,             | Keys and help window              |
| Cmd-Shift-,       | Read `~/.surfer/config.toml` again  |
| Cmd-Shift-w       | Close the window and its buffers  |
| Opt-Cmd-+, Opt-Cmd--, Opt-Cmd-0 | Opacity: more, less, reset |
| Cmd-w             | Close the buffer (the window closes with its last buffer) |
| Cmd-^, Cmd-6      | Alternate buffer, as Ctrl-^ in vim |
| Cmd-], Cmd-[      | Next / previous buffer, as :bn and :bp |
| Cmd-f             | Find in the page                  |
| Cmd-/             | Search the web                    |
| Cmd-g, Cmd-Shift-g| Next / previous match             |
| Cmd-n             | Hint mode on / off (see below)    |
| Cmd-h, Cmd-l      | Back / forward                    |
| Cmd-r, Cmd-Shift-r| Reload / reload without the cache |
| Esc, Cmd-.        | Stop                              |
| Cmd-j, Cmd-k      | Scroll down / up                  |
| Cmd-Space, Cmd-b  | Page down / up                    |
| Cmd-i, Cmd-u      | Scroll right / left               |
| Cmd-+, Cmd--, Cmd-0 | Zoom in / out / reset           |
| Cmd-y             | Copy the URI                      |
| Cmd-p             | Go to the URI on the clipboard    |
| Cmd-Shift-p       | Print                             |
| Cmd-t             | Show the certificate              |
| F11, Cmd-Ctrl-f   | Fullscreen                        |
| Cmd-Shift-o       | Web inspector                     |
| Cmd-Shift-s/i/m/t | Toggle JavaScript, images, styles, strict TLS |
| Cmd-Shift-b       | Toggle dark mode                  |

Cmd-click or middle-click a link to open it in a new hidden buffer, as
`:badd` in vim. Cmd-Shift-click opens it in a new window. A link that a
page opens in a new tab (`target="_blank"`) opens in a new buffer on the
screen (`target_blank = "show"`) or in the background (`"background"`). A
window that a script opens, such as a login popup, is shown at once. Each
new buffer shows a short message at the top of the window, for example
`new buffer 3/3 · Cmd-^ goes back`. The back and forward mouse buttons go back
and forward.

## Files

- `~/.surfer/config.toml` has the settings (see above).
- `~/.surfer/bookmarks` has one bookmark on each line: the uri, a space and
  the title. Edit it by hand to remove or change bookmarks.
- `~/.surfer/readlater` is the read-later list, in the format of the
  bookmarks, the oldest first.
- `~/.surfer/history` has one visit on each line: the time, the uri and the
  title. Ephemeral mode does not write it.
- `~/.surfer/script.js` runs on each page.
- `~/.surfer/styles/default.css` applies to each page. Change the `STYLES`
  table in `config.rs` to use other files for other sites.
- Downloads go to `~/Downloads`.

## Differences from surf

- The Go and Find prompts are in the window. surf uses dmenu and xprop.
- There is no cookie policy, cookie file, disk cache flag, caret browsing or
  geolocation. WKWebView has no public interface for them.
- There is no `-e` (embed) or `-w` (window id). They need X11.
- Cmd-Shift-o uses a private WebKit call to open the inspector. If it stops
  working, right-click the page and select Inspect Element.

## License

MIT/X Consortium License. See `LICENSE`.
