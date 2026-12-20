use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

// Keep the version shown by Explorer, Windows Installer and the updater in
// sync. Generate resources in Cargo's per-target directory, never in assets/.
fn windows_resources(out: &Path) {
    let numeric = [
        env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"),
        env!("CARGO_PKG_VERSION_PATCH"),
        "0",
    ];
    let resource = include_str!("assets/rabbit.rc")
        .replace("RABBIT_NUMERIC_VERSION", &numeric.join(","))
        .replace("RABBIT_VERSION", env!("CARGO_PKG_VERSION"));
    let manifest =
        include_str!("assets/rabbit.manifest").replace("RABBIT_VERSION", &numeric.join("."));
    fs::write(out.join("rabbit.rc"), resource).expect("write versioned Windows resource");
    fs::write(out.join("rabbit.manifest"), manifest).expect("write Windows manifest");
    fs::copy("assets/rabbit.ico", out.join("rabbit.ico")).expect("stage Windows icon");
}

fn main() {
    for file in [
        "Cargo.toml",
        "assets/rabbit.rc",
        "assets/rabbit.ico",
        "assets/rabbit.manifest",
    ] {
        println!("cargo:rerun-if-changed={file}");
    }
    println!("cargo:rerun-if-env-changed=WINDRES");
    if env::var_os("CARGO_FEATURE_DESKTOP").is_none()
        || env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
    {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    windows_resources(&out);
    let msvc = env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    let path = out.join(if msvc { "rabbit.res" } else { "rabbit-res.o" });
    let result = if msvc {
        Command::new("rc.exe")
            .current_dir(&out)
            .args(["/nologo", "/fo"])
            .arg(&path)
            .arg("rabbit.rc")
            .status()
    } else {
        let rc = env::var_os("WINDRES").unwrap_or_else(|| "windres".into());
        Command::new(rc)
            .current_dir(&out)
            .args(["-DRABBIT_GNU", "-i", "rabbit.rc", "-O", "coff", "-o"])
            .arg(&path)
            .status()
    };
    match result {
        Ok(code) if code.success() => {
            println!("cargo:rustc-link-arg-bin=rabbit={}", path.display())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            println!(
                "cargo:warning=Windows resource compiler unavailable. Building without Explorer icon."
            );
        }
        r => panic!("Windows resource compilation failed: {r:?}"),
    }
}
