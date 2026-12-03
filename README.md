# macsurf

macsurf is a port of [surf](https://surf.suckless.org), the simple web
browser from suckless, to macOS. It is written in Rust. It uses Cocoa and
WKWebView, through the [objc2](https://github.com/madsmtm/objc2) bindings,
in place of GTK and WebKitGTK, because WebKitGTK does not build on macOS.

macsurf keeps the surf design: one window for each page, no browser chrome,
and all configuration in a source file that you compile in.

## Requirements

- macOS 14 or later
- Rust 1.85 or later (`cargo`)
- The Xcode command line tools (`xcode-select --install`)

## Build and install

```sh
make            # ./surf
make app        # surf.app
make install    # /usr/local/bin/surf and /Applications/surf.app
```

The first build copies `config.def.rs` to `config.rs`. Edit `config.rs`
and build again to change the configuration. `cargo build --release` also
works; `make` copies the binary to `./surf` and makes the app bundle.

## Source

| File             | Contents                                         |
|------------------|--------------------------------------------------|
| `config.def.rs`  | The default configuration: settings, keys, buttons |
| `src/main.rs`    | Command line, application, menu, key and mouse events |
| `src/client.rs`  | One window: the web view, the prompt and the delegates |
| `src/actions.rs` | The functions that keys and buttons call         |
| `src/types.rs`   | The types that the configuration uses            |
| `build.rs`       | Copies the configuration and puts Info.plist in the binary |

## Use

```sh
surf [-dDfFiIkKmMnNsStTv] [-C stylefile] [-r scriptfile] [-u useragent] [-z zoomlevel] [uri]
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

The window title shows the state: `ISMTd:T | title`. A capital letter means
that the feature is on: images, JavaScript, styles, strict TLS and dark
mode. After the colon, `T` means a trusted HTTPS page, `U` means an
untrusted or mixed page and `-` means no HTTPS.

## Keys

MODKEY is Cmd. Cmd-c, Cmd-v, Cmd-x, Cmd-a, Cmd-z, Cmd-w, Cmd-m and Cmd-q
keep their usual macOS meaning.

| Key               | Action                            |
|-------------------|-----------------------------------|
| Cmd-g             | Go to a URI                       |
| Cmd-f, Cmd-/      | Find                              |
| Cmd-n, Cmd-Shift-n| Next / previous match             |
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
| Cmd-Shift-s/i/m/t/d | Toggle JavaScript, images, styles, strict TLS, dark mode |

Cmd-click or middle-click a link to open it in a new window. The back and
forward mouse buttons go back and forward.

## Files

- `~/.surf/script.js` runs on each page.
- `~/.surf/styles/default.css` applies to each page. Change the `STYLES`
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
