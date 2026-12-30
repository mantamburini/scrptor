//! Puts the icons and the style of the interface in the program.

use std::path::Path;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=data");
    let target =
        Path::new(&std::env::var("OUT_DIR").expect("set by cargo")).join("scrptor.gresource");
    let done = Command::new("glib-compile-resources")
        .arg("--sourcedir=data")
        .arg(format!("--target={}", target.display()))
        .arg("data/scrptor.gresource.xml")
        .status()
        .expect("glib-compile-resources, which comes with the development files of GLib");
    assert!(done.success(), "the icons were not compiled");
}
