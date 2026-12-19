//! Read package parts in memory only, with independent entry and expanded-size
//! limits. ZIP names never become filesystem paths.
use anyhow::{Context, Result, ensure};
use std::io::{Cursor, Read};

pub(super) struct Archive<'a> {
    entries: zip::ZipArchive<Cursor<&'a [u8]>>,
    remaining: u64,
}
impl<'a> Archive<'a> {
    pub fn open(bytes: &'a [u8]) -> Result<Self> {
        let entries = zip::ZipArchive::new(Cursor::new(bytes)).context("无法打开文档包")?;
        ensure!(entries.len() <= 32_768, "文档包中的文件过多");
        Ok(Self {
            entries,
            remaining: 512 * 1024 * 1024,
        })
    }
    pub fn bytes(&mut self, name: &str, limit: u64) -> Result<Vec<u8>> {
        ensure!(
            !name.is_empty()
                && !name.contains(['\\', ':', '\0'])
                && !name.split('/').any(|v| matches!(v, "." | ".." | "")),
            "文档内部路径无效。"
        );
        let file = self
            .entries
            .by_name(name)
            .with_context(|| format!("无法读取文档中的 {name}"))?;
        let size = file.size();
        ensure!(
            !file.encrypted() && !file.is_symlink() && file.is_file(),
            "不支持加密文件或链接。"
        );
        ensure!(
            size <= limit.min(self.remaining),
            "文档解压后过大，请拆分后再导入。"
        );
        let mut data = Vec::with_capacity(size.min(1024 * 1024) as usize);
        file.take(size + 1).read_to_end(&mut data)?;
        ensure!(size == data.len() as u64, "文档包内容长度不一致。");
        self.remaining -= size;
        Ok(data)
    }
    pub fn text(&mut self, name: &str) -> Result<String> {
        let bytes = self.bytes(name, 64 * 1024 * 1024)?;
        crate::storage::decode(&bytes).map(|t| t.0)
    }
    pub fn has(&self, name: &str) -> bool {
        self.entries.index_for_name(name).is_some()
    }
    pub fn check_sizes(mut self) -> Result<()> {
        for index in 0..self.entries.len() {
            let file = self.entries.by_index_raw(index)?;
            ensure!(
                file.size() <= 128 * 1024 * 1024 && file.size() <= self.remaining,
                "工作簿展开后过大，请拆分后再导入。"
            );
            self.remaining -= file.size();
        }
        Ok(())
    }
}

pub(super) fn xml(input: &str) -> Result<roxmltree::Document<'_>> {
    let options = roxmltree::ParsingOptions {
        allow_dtd: false,
        nodes_limit: 2_000_000,
        ..Default::default()
    };
    Ok(roxmltree::Document::parse_with_options(input, options)?)
}
