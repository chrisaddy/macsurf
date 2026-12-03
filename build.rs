// See LICENSE file for copyright and license details.
//
// Copies config.def.rs to config.rs on the first build, the same as the
// config.h step of suckless programs, and puts Info.plist into the binary.
use std::{env, fs, path::Path};

fn main() {
    let dir = env::var("CARGO_MANIFEST_DIR").unwrap();
    let dir = Path::new(&dir);
    let out = env::var("OUT_DIR").unwrap();

    let config = dir.join("config.rs");
    if !config.exists() {
        fs::copy(dir.join("config.def.rs"), &config).expect("copy config.def.rs");
    }

    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let plist = fs::read_to_string(dir.join("Info.plist"))
        .expect("read Info.plist")
        .replace("VERSION", &version);
    let plistout = Path::new(&out).join("Info.plist");
    fs::write(&plistout, plist).expect("write Info.plist");

    println!("cargo:rustc-link-arg-bins=-Wl,-sectcreate,__TEXT,__info_plist,{}",
             plistout.display());
    println!("cargo:rerun-if-changed=config.def.rs");
    println!("cargo:rerun-if-changed=config.rs");
    println!("cargo:rerun-if-changed=Info.plist");
}
