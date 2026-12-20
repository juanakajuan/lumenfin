use std::{env, io, path::PathBuf, process::Command};

fn main() -> io::Result<()> {
    println!("cargo:rerun-if-changed=src/wayland_video.c");
    println!("cargo:rerun-if-env-changed=CC");
    println!("cargo:rerun-if-env-changed=AR");
    let cc = env::var_os("CC").unwrap_or_else(|| "cc".into());
    let ar = env::var_os("AR").unwrap_or_else(|| "ar".into());
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").ok_or(io::ErrorKind::NotFound)?);
    let obj = out_dir.join("wayland_video.o");
    let lib = out_dir.join("liblumenfin_wayland_video.a");

    let cc_status = Command::new(cc)
        .args([
            "-std=c17",
            "-O3",
            "-fPIC",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-Wconversion",
            "-c",
            "src/wayland_video.c",
            "-o",
        ])
        .arg(&obj)
        .status()?;
    if !cc_status.success() {
        return Err(io::Error::other(
            "Failed to compile src/wayland_video.c with cc.",
        ));
    }

    let ar_status = Command::new(ar)
        .args(["rcs"])
        .arg(&lib)
        .arg(&obj)
        .status()?;
    if !ar_status.success() {
        return Err(io::Error::other(
            "Failed to archive liblumenfin_wayland_video.a with ar.",
        ));
    }

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=lumenfin_wayland_video");
    println!("cargo:rustc-link-lib=wayland-egl");
    println!("cargo:rustc-link-lib=wayland-client");
    println!("cargo:rustc-link-lib=EGL");
    println!("cargo:rustc-link-lib=mpv");
    Ok(())
}
