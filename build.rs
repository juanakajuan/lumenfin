use std::{env, path::PathBuf, process::Command};

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=src/video.c");
    println!("cargo:rerun-if-env-changed=CC");
    let cc = env::var_os("CC").unwrap_or_else(|| "cc".into());
    let out = PathBuf::from(env::var_os("OUT_DIR").ok_or(std::io::ErrorKind::NotFound)?)
        .join("lumenfin-video");
    let mut cmd = Command::new(cc);
    cmd.args([
        "-std=c17",
        "-O3",
        "-Wall",
        "-Wextra",
        "-Werror",
        "-Wconversion",
    ]);
    if env::var("PROFILE").as_deref() == Ok("release") {
        cmd.arg("-s");
    }
    let status = cmd
        .args(["src/video.c", "-lmpv", "-o"])
        .arg(&out)
        .status()?;
    if !status.success() {
        return Err(std::io::Error::other(
            "Install the libmpv development files to build the video renderer.",
        ));
    }
    println!("cargo:rustc-env=LUMENFIN_RENDERER={}", out.display());
    Ok(())
}
