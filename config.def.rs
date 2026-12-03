// See LICENSE file for copyright and license details.
//
// The first build copies this file to config.rs. Edit config.rs and build
// again to change the configuration.

/// Append the surf version to the user agent.
pub const SURF_USERAGENT: bool = true;
/// Or override the whole user agent string, if it is not empty.
pub const FULL_USERAGENT: &str = "";
/// WebKit leaves out the browser token, and many sites need one.
pub const UA_APPNAME: &str = "Version/26.0 Safari/605.1.15";
pub const SCRIPTFILE: &str = "~/.surf/script.js";
pub const STYLEDIR: &str = "~/.surf/styles/";
pub const DOWNLOADDIR: &str = "~/Downloads/";

/// Default parameters. Per-uri parameters (URIPARAMS) override them, the
/// command line overrides both, and a toggle key overrides all of them.
pub const DEFCONFIG: Config = Config {
    access_microphone: false,
    access_webcam: false,
    dark_mode: false,
    ephemeral: false,
    inspector: false,
    javascript: true,
    kiosk_mode: false,
    load_images: true,
    media_manual_play: true,
    run_in_fullscreen: false,
    show_indicators: true,
    strict_tls: true,
    style: true,
    zoom_level: 1.0,
};

/// The first entry whose regex matches the uri applies.
pub const URIPARAMS: &[UriParams] = &[
    UriParams {
        uri: r"(://|\.)suckless\.org(/|$)",
        set: Params { javascript: Some(false), ..Params::NONE },
    },
];

/// Default window size: width, height.
pub const WINSIZE: (f64, f64) = (800.0, 600.0);

/// The command that opens a uri that surf does not show itself, for
/// example mailto: links. surf adds the uri as the last argument.
pub const PLUMB: &[&str] = &["/usr/bin/open"];

/// Site styles: (regex, file in STYLEDIR). The first match applies.
pub const STYLES: &[(&str, &str)] = &[
    (".*", "default.css"),
];

pub const MODKEY: Mods = CMD;

/// Hotkeys. A key is the character that the key types without modifiers,
/// in lower case. Cmd-c, Cmd-v, Cmd-x, Cmd-a, Cmd-z, Cmd-w, Cmd-m and Cmd-q
/// are in the menu bar and keep their usual macOS meaning.
pub const KEYS: &[Key] = &[
    //    modifier          key        function          argument
    Key { m: MODKEY,         k: 'g',    f: prompt,        a: Arg::Prompt(Prompt::Go) },
    Key { m: MODKEY,         k: 'f',    f: prompt,        a: Arg::Prompt(Prompt::Find) },
    Key { m: MODKEY,         k: '/',    f: prompt,        a: Arg::Prompt(Prompt::Find) },

    Key { m: 0,              k: KEY_ESCAPE, f: stop,      a: Arg::None },
    Key { m: MODKEY,         k: '.',    f: stop,          a: Arg::None },

    Key { m: MODKEY | SHIFT, k: 'r',    f: reload,        a: Arg::I(1) },
    Key { m: MODKEY,         k: 'r',    f: reload,        a: Arg::I(0) },

    Key { m: MODKEY,         k: 'l',    f: navigate,      a: Arg::I(1) },
    Key { m: MODKEY,         k: 'h',    f: navigate,      a: Arg::I(-1) },

    // vertical and horizontal scrolling, in viewport percentage
    Key { m: MODKEY,         k: 'j',    f: scrollv,       a: Arg::I(10) },
    Key { m: MODKEY,         k: 'k',    f: scrollv,       a: Arg::I(-10) },
    Key { m: MODKEY,         k: ' ',    f: scrollv,       a: Arg::I(50) },
    Key { m: MODKEY,         k: 'b',    f: scrollv,       a: Arg::I(-50) },
    Key { m: MODKEY,         k: 'i',    f: scrollh,       a: Arg::I(10) },
    Key { m: MODKEY,         k: 'u',    f: scrollh,       a: Arg::I(-10) },

    Key { m: MODKEY | SHIFT, k: 'j',    f: zoom,          a: Arg::I(-1) },
    Key { m: MODKEY | SHIFT, k: 'k',    f: zoom,          a: Arg::I(1) },
    Key { m: MODKEY | SHIFT, k: 'q',    f: zoom,          a: Arg::I(0) },
    Key { m: MODKEY,         k: '-',    f: zoom,          a: Arg::I(-1) },
    Key { m: MODKEY,         k: '+',    f: zoom,          a: Arg::I(1) },
    Key { m: MODKEY,         k: '=',    f: zoom,          a: Arg::I(1) },
    Key { m: MODKEY,         k: '0',    f: zoom,          a: Arg::I(0) },

    Key { m: MODKEY,         k: 'p',    f: clipboard,     a: Arg::I(1) },
    Key { m: MODKEY,         k: 'y',    f: clipboard,     a: Arg::I(0) },

    Key { m: MODKEY,         k: 'n',    f: find,          a: Arg::I(1) },
    Key { m: MODKEY | SHIFT, k: 'n',    f: find,          a: Arg::I(-1) },

    Key { m: MODKEY | SHIFT, k: 'p',    f: print,         a: Arg::None },
    Key { m: MODKEY,         k: 't',    f: showcert,      a: Arg::None },

    Key { m: 0,              k: KEY_F11, f: togglefullscreen, a: Arg::None },
    Key { m: MODKEY | CTRL,  k: 'f',    f: togglefullscreen, a: Arg::None },
    Key { m: MODKEY | SHIFT, k: 'o',    f: toggleinspector,  a: Arg::None },

    Key { m: MODKEY | SHIFT, k: 's',    f: toggle,        a: Arg::Toggle(Toggle::JavaScript) },
    Key { m: MODKEY | SHIFT, k: 'i',    f: toggle,        a: Arg::Toggle(Toggle::LoadImages) },
    Key { m: MODKEY | SHIFT, k: 't',    f: toggle,        a: Arg::Toggle(Toggle::StrictTls) },
    Key { m: MODKEY | SHIFT, k: 'm',    f: toggle,        a: Arg::Toggle(Toggle::Style) },
    Key { m: MODKEY | SHIFT, k: 'd',    f: toggle,        a: Arg::Toggle(Toggle::DarkMode) },
];

/// Mouse buttons. OnLink is a click that follows a link.
pub const BUTTONS: &[Button] = &[
    //       target         mask    button             function         argument
    Button { t: OnLink, m: 0,      b: BTN_MIDDLE,  f: clicknewwindow, a: Arg::None },
    Button { t: OnLink, m: MODKEY, b: BTN_MIDDLE,  f: clicknewwindow, a: Arg::None },
    Button { t: OnLink, m: MODKEY, b: BTN_LEFT,    f: clicknewwindow, a: Arg::None },
    Button { t: OnAny,  m: 0,      b: BTN_BACK,    f: clicknavigate,  a: Arg::I(-1) },
    Button { t: OnAny,  m: 0,      b: BTN_FORWARD, f: clicknavigate,  a: Arg::I(1) },
];
