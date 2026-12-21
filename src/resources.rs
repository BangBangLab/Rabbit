//! Read-only application resources, independent of the working directory.
//! Opening a document must never make its folder an implicit source of models.
use std::path::{Path, PathBuf};

fn beside(executable: &Path, name: &str) -> Option<PathBuf> {
    let bin = executable.parent()?;
    if bin.ends_with("Contents/MacOS") {
        let resources = bin.parent()?.join("Resources").join(name);
        if resources.is_dir() {
            return Some(resources);
        }
    }
    let portable = bin.join(name);
    if portable.is_dir() {
        return Some(portable);
    }
    // cargo run and test executables may be several levels below target/.
    for target in bin.ancestors().take(9) {
        if target.file_name().is_some_and(|s| s == "target")
            && let Some(root) = target.parent()
            && root.join("Cargo.toml").is_file()
            && root.join(name).is_dir()
        {
            return Some(root.join(name));
        }
    }
    None
}

/// Locate the installed guides without consulting the current working
/// directory (which can belong to an untrusted document).
pub fn documentation() -> Option<PathBuf> {
    docs_at(&std::env::current_exe().ok()?)
}

fn docs_at(exe: &Path) -> Option<PathBuf> {
    let bin = exe.parent()?;
    let root = if bin.ends_with("usr/lib/rabbit-markdown") {
        bin.parent()?
            .parent()?
            .join("share/doc/rabbit-markdown/docs")
    } else {
        beside(exe, "docs")?
    };
    root.join("使用指南.md").is_file().then_some(root)
}

fn resource(name: &str, variable: &str) -> Option<PathBuf> {
    std::env::var_os(variable)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| beside(&std::env::current_exe().ok()?, name))
}

pub(crate) fn models() -> Option<PathBuf> {
    resource("models", "RABBIT_MODEL_DIR")
}

pub(crate) fn fonts() -> Option<PathBuf> {
    resource("fonts", "RABBIT_FONT_DIR")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn desktop_guides_use_the_layout_of_each_installer() -> std::io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        for (exe, rel) in [
            ("Rabbit/Rabbit.exe", "Rabbit/docs"),
            ("Portable/rabbit", "Portable/docs"),
            (
                "usr/lib/rabbit-markdown/rabbit",
                "usr/share/doc/rabbit-markdown/docs",
            ),
            (
                "Rabbit.app/Contents/MacOS/rabbit",
                "Rabbit.app/Contents/Resources/docs",
            ),
            ("target/release/rabbit", "docs"),
        ] {
            let docs = root.join(rel);
            let executable = root.join(exe);
            fs::create_dir_all(&docs)?;
            assert_eq!(docs_at(&executable), None);
            fs::write(docs.join("使用指南.md"), "guide")?;
            if rel == "docs" {
                assert_eq!(docs_at(&executable), None);
                fs::write(root.join("Cargo.toml"), "")?;
            }
            assert_eq!(docs_at(&executable), Some(docs));
        }
        assert_eq!(docs_at(&root.join("unrelated/rabbit")), None);
        Ok(())
    }

    #[test]
    fn resources_follow_the_executable_portable_app_or_cargo_layout() -> std::io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let mac = root.join("Rabbit 1.0.app/Contents");
        let bundle = mac.join("Resources/models");
        let portable = root.join("models");
        fs::create_dir_all(&bundle)?;
        fs::create_dir(&portable)?;
        for bin in ["Rabbit", "rabbit-cli"] {
            assert_eq!(beside(&root.join(bin), "models"), Some(portable.clone()));
            assert_eq!(
                beside(&mac.join("MacOS").join(bin), "models"),
                Some(bundle.clone())
            );
        }
        let dev = root.join("target/i686-unknown-linux-gnu/release/rabbit");
        assert!(beside(&dev, "models").is_none());
        fs::write(root.join("Cargo.toml"), "")?;
        assert_eq!(beside(&dev, "models"), Some(portable));
        assert!(beside(&root.join("notes/rabbit"), "models").is_none());
        Ok(())
    }
}
