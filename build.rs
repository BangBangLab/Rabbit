use std::{env, path::PathBuf, process::Command};

fn main() {
    for file in [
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
    let msvc = env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    let path = out.join(if msvc { "rabbit.res" } else { "rabbit-res.o" });
    let result = if msvc {
        Command::new("rc.exe")
            .current_dir("assets")
            .args(["/nologo", "/fo"])
            .arg(&path)
            .arg("rabbit.rc")
            .status()
    } else {
        let rc = env::var_os("WINDRES").unwrap_or_else(|| "windres".into());
        Command::new(rc)
            .current_dir("assets")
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
