// See LICENSE file for copyright and license details.
#![allow(dead_code)] // config.rs can use all of these

use crate::client::Client;

/// Modifier masks, with the values of NSEventModifierFlags.
pub type Mods = usize;
pub const SHIFT: Mods = 1 << 17;
pub const CTRL: Mods = 1 << 18;
pub const OPT: Mods = 1 << 19;
pub const CMD: Mods = 1 << 20;
pub const MODMASK: Mods = SHIFT | CTRL | OPT | CMD;

pub const KEY_ESCAPE: char = '\u{1b}';
pub const KEY_F11: char = '\u{f70e}'; // NSF11FunctionKey
pub const KEY_DELETE: char = '\u{7f}'; // the delete (backspace) key

/// Mouse buttons, with the values of NSEvent.buttonNumber.
pub const BTN_LEFT: isize = 0;
pub const BTN_RIGHT: isize = 1;
pub const BTN_MIDDLE: isize = 2;
pub const BTN_BACK: isize = 3;
pub const BTN_FORWARD: isize = 4;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Target {
    OnLink,
    OnAny,
}
pub use Target::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Prompt {
    Go,
    Find,
    Search,
    /// The go menu with the read-later list only.
    Later,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Toggle {
    Block,
    DarkMode,
    Inspector,
    JavaScript,
    LoadImages,
    StrictTls,
    Style,
}

/// A page that surf makes itself (see pages.rs).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Later,
    Bookmarks,
}

#[derive(Clone, Copy)]
pub enum Arg {
    None,
    Page(Page),
    I(i32),
    Prompt(Prompt),
    Toggle(Toggle),
}

impl Arg {
    pub fn i(&self) -> i32 {
        match *self {
            Arg::I(i) => i,
            _ => 0,
        }
    }
}

pub struct Key {
    pub m: Mods,
    pub k: char,
    pub f: fn(&Client, &Arg),
    pub a: Arg,
}

pub struct Button {
    pub t: Target,
    pub m: Mods,
    pub b: isize,
    pub f: fn(&Client, &Arg, Option<&str>),
    pub a: Arg,
}

/// Makes Config, with a value for each parameter, and Params, with an
/// optional value for each parameter that overrides the Config value.
macro_rules! params {
    ($($name:ident: $t:ty),* $(,)?) => {
        #[derive(Clone, Copy)]
        pub struct Config { $(pub $name: $t),* }

        #[derive(Clone, Copy, serde::Deserialize)]
        #[serde(default, deny_unknown_fields)]
        pub struct Params { $(pub $name: Option<$t>),* }

        impl Default for Params {
            fn default() -> Self {
                Params::NONE
            }
        }

        impl Params {
            pub const NONE: Params = Params { $($name: None),* };

            pub fn apply(&self, c: &mut Config) {
                $(if let Some(v) = self.$name { c.$name = v; })*
            }
        }
    };
}

params! {
    access_microphone: bool,
    access_webcam: bool,
    dark_mode: bool,
    ephemeral: bool,
    inspector: bool,
    javascript: bool,
    kiosk_mode: bool,
    load_images: bool,
    media_manual_play: bool,
    run_in_fullscreen: bool,
    show_indicators: bool,
    strict_tls: bool,
    style: bool,
    zoom_level: f64,
    block: bool,
}

impl Toggle {
    /// The value of this parameter in c.
    pub fn get(self, c: &Config) -> bool {
        match self {
            Toggle::Block => c.block,
            Toggle::DarkMode => c.dark_mode,
            Toggle::Inspector => c.inspector,
            Toggle::JavaScript => c.javascript,
            Toggle::LoadImages => c.load_images,
            Toggle::StrictTls => c.strict_tls,
            Toggle::Style => c.style,
        }
    }

    /// Sets this parameter in p.
    pub fn set(self, p: &mut Params, v: bool) {
        match self {
            Toggle::Block => p.block = Some(v),
            Toggle::DarkMode => p.dark_mode = Some(v),
            Toggle::Inspector => p.inspector = Some(v),
            Toggle::JavaScript => p.javascript = Some(v),
            Toggle::LoadImages => p.load_images = Some(v),
            Toggle::StrictTls => p.strict_tls = Some(v),
            Toggle::Style => p.style = Some(v),
        }
    }
}

pub struct UriParams {
    pub uri: &'static str,
    pub set: Params,
}
