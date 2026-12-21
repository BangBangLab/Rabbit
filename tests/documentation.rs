//! Check the links people use to get from the README to an installer or guide.
//! No network requests are made by the test suite.
use anyhow::{Context, Result, ensure};
use percent_encoding::percent_decode_str;
use pulldown_cmark::{CowStr, Event, Options, Parser, Tag};
use std::{collections::BTreeSet, fs, path::Path};

fn links(text: &str) -> impl Iterator<Item = CowStr<'_>> {
    Parser::new_ext(text, Options::ENABLE_TABLES).filter_map(|event| match event {
        Event::Start(Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. }) => Some(dest_url),
        _ => None,
    })
}

#[test]
fn guide_links_images_and_examples_exist() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut sources = vec![
        root.join("README.md"),
        root.join("README.en.md"),
        root.join("licenses/README.md"),
        root.join("models/README.md"),
    ];
    for entry in fs::read_dir(root.join("docs"))? {
        let path = entry?.path();
        if path.extension().is_some_and(|ext| ext == "md") {
            sources.push(path);
        }
    }
    for source in sources {
        let text = fs::read_to_string(&source)?;
        for url in links(&text) {
            let relative = url.split(['#', '?']).next().unwrap_or_default();
            if relative.is_empty() || relative.contains(':') || relative.starts_with("//") {
                continue;
            }
            let path = percent_decode_str(relative).decode_utf8()?;
            let target = source.parent().unwrap().join(path.as_ref());
            ensure!(
                target.exists(),
                "Broken link in {}: {url}",
                source.display()
            );
        }
    }
    Ok(())
}

fn downloads(text: &str) -> BTreeSet<String> {
    links(text)
        .filter_map(|url| {
            url.strip_prefix("https://github.com/BangBangLab/Rabbit-Markdown/releases/download/")
                .map(str::to_owned)
        })
        .collect()
}

#[test]
fn readme_downloads_match_the_published_release_notes() -> Result<()> {
    // The advertised release may differ from the current development version.
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let zh = fs::read_to_string(root.join("README.md"))?;
    let en = fs::read_to_string(root.join("README.en.md"))?;
    assert!(links(&zh).any(|link| &*link == "README.en.md"));
    assert!(links(&en).any(|link| &*link == "README.md"));
    let files = downloads(&zh);
    assert_eq!(files.len(), 23);
    assert_eq!(files, downloads(&en));
    let (tag, _) = files
        .first()
        .and_then(|link| link.split_once('/'))
        .context("No release download links in README")?;
    let notes = fs::read_to_string(root.join(format!(".github/releases/{tag}.md")))?;
    // Older notes predate the move to Rabbit-Markdown.
    let notes = notes.replace("BangBangLab/Rabbit/", "BangBangLab/Rabbit-Markdown/");
    assert_eq!(files, downloads(&notes));
    Ok(())
}
