//! Builds the Swift MusicKit shim as a static library and links it, with the Swift runtime.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=shim/Package.swift");
    println!("cargo:rerun-if-changed=shim/Sources");

    let scratch = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("swift");
    let swift = |extra: &[&str]| {
        let mut cmd = Command::new("swift");
        cmd.args([
            "build",
            "-c",
            "release",
            "--package-path",
            "shim",
            "--scratch-path",
        ])
        .arg(&scratch)
        .args(extra);
        cmd
    };
    let status = swift(&[])
        .status()
        .expect("`swift` not found: install Xcode");
    assert!(status.success(), "building the Swift shim failed");
    let bin = swift(&["--show-bin-path"]).output().unwrap();
    println!(
        "cargo:rustc-link-search=native={}",
        String::from_utf8(bin.stdout).unwrap().trim()
    );
    println!("cargo:rustc-link-lib=static=CadenceShim");

    // The static library autolinks the Swift runtime; the linker needs to know where it lives.
    let xcrun = |args: &[&str]| {
        let out = Command::new("xcrun").args(args).output().expect("xcrun");
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    let swiftc = PathBuf::from(xcrun(&["--find", "swiftc"]));
    let toolchain_lib = swiftc
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("lib/swift/macosx");
    println!("cargo:rustc-link-search=native={}", toolchain_lib.display());
    println!(
        "cargo:rustc-link-search=native={}/usr/lib/swift",
        xcrun(&["--show-sdk-path"])
    );
    println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
    println!("cargo:rustc-link-lib=framework=MusicKit");
    println!("cargo:rustc-link-lib=framework=Foundation");
}
