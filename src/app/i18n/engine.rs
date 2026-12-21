//! Adapt messages from the shared library at the desktop boundary. The CLI
//! and document exporters retain their original text. Only complete, known
//! diagnostics are eligible. Captured paths and third-party details are opaque.
use super::{ACTIVE, ENGINE, Language, format_message};
use std::{fmt::Display, sync::LazyLock};

struct Pattern {
    key: &'static str,
    parts: Vec<&'static str>,
    translations: &'static [String; 7],
}

static PATTERNS: LazyLock<Vec<Pattern>> = LazyLock::new(|| {
    let slots = regex::Regex::new(r"\{\d+\}").unwrap();
    let mut patterns: Vec<_> = ENGINE
        .iter()
        .filter(|(key, _)| key.contains("{0}"))
        .map(|(key, translations)| Pattern {
            key,
            parts: slots.split(key).collect(),
            translations,
        })
        .collect();
    // Prefer specific errors over generic contexts like "cannot open ...".
    patterns.sort_by_key(|p| std::cmp::Reverse((p.parts[0].len(), p.key.len())));
    patterns
});

impl Pattern {
    fn translate(&self, input: &str, language: Language, depth: u8) -> Option<String> {
        let (prefix, rest) = self.parts.split_first()?;
        let (suffix, separators) = rest.split_last()?;
        let mut body = input.strip_prefix(prefix)?.strip_suffix(suffix)?;
        let mut args = Vec::with_capacity(rest.len());
        for separator in separators {
            let (arg, tail) = body.split_once(separator)?;
            args.push(arg);
            body = tail;
        }
        // Only these wrappers contain another library diagnostic in the
        // final slot. Never inspect arbitrary path, markup or regex arguments.
        let detail;
        let pages;
        if matches!(
            self.key,
            "第 {0} 页：{1}"
                | "第 {0} 卷　{1}"
                | "第 {0} 页识别提示：{1}"
                | "部分配图没有导入：{0}"
                | "部分页面保留为图片。{0}"
                | "第 {0} 页保留为图片。{1}"
                | "第 {0} 页解码失败。{1}"
                | "无法读取扫描文件。{0}"
                | "第 {0} 页{1}没有提取出内容。若原文有字，可按页重新识别。"
        ) {
            if self.key.starts_with("第 {0} 页{1}") && language != Language::Ja {
                pages = args[0].replace('、', ", ");
                args[0] = &pages;
            }
            detail = localized(body, language, depth + 1);
            body = &detail;
        }
        args.push(body);
        if matches!(
            self.key,
            "无法完整解码 {0} 文稿，请检查编码。"
                | "未能完整读取 {0} 文稿 {1}"
                | "无法完整写入 {0}，请检查文件或另存为 UTF-8。"
                | "文件头标明编码为 {0}。"
        ) && matches!(args[0], "UTF-16 LE (无 BOM)" | "UTF-16 BE (无 BOM)")
            && let Some(label) = ENGINE.get(args[0])
        {
            args[0] = &label[language as usize];
        }
        let values: Vec<_> = args.iter().map(|s| s as &dyn Display).collect();
        Some(format_message(
            &self.translations[language as usize],
            &values,
        ))
    }
}

pub(in crate::app) fn diagnostic(input: &str) -> String {
    let language = ACTIVE.get();
    localized(input, language, 0)
}

fn localized(input: &str, language: Language, depth: u8) -> String {
    if language == Language::Zh || depth >= 4 {
        return input.to_owned();
    }
    if let Some(row) = ENGINE.get(input) {
        return row[language as usize].clone();
    }
    PATTERNS
        .iter()
        .find_map(|p| p.translate(input, language, depth))
        .unwrap_or_else(|| input.to_owned())
}

/// Keep context boundaries intact for cached failures and parallel jobs.
/// The UI may change language after the error occurs.
pub(in crate::app) struct ErrorChain(Vec<String>);

impl From<String> for ErrorChain {
    fn from(reason: String) -> Self {
        Self(vec![reason])
    }
}

impl From<anyhow::Error> for ErrorChain {
    fn from(error: anyhow::Error) -> Self {
        Self(error.chain().map(ToString::to_string).collect())
    }
}

impl Display for ErrorChain {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (i, cause) in self.0.iter().enumerate() {
            if i > 0 {
                f.write_str(": ")?;
            }
            f.write_str(&diagnostic(cause))?;
        }
        Ok(())
    }
}

pub(in crate::app) fn error_chain(error: anyhow::Error) -> String {
    ErrorChain::from(error).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_parameters_remain_opaque() {
        let _language = Language::En.enter();
        assert_eq!(
            diagnostic("正则表达式无效，unexpected ("),
            "Invalid regular expression: unexpected ("
        );
        assert_eq!(
            diagnostic("页码应在 1 至 42 之间。"),
            "Page number must be between 1 and 42."
        );
        assert_eq!(
            diagnostic("起始页不能大于结束页。"),
            "Start page cannot exceed end page."
        );
        assert_eq!(
            diagnostic("无法打开 C:/设置/{2}/中文.md"),
            "Cannot open C:/设置/{2}/中文.md"
        );
        assert_eq!(diagnostic("设置"), "设置");
        assert_eq!(diagnostic("other: 无法打开 test"), "other: 无法打开 test");
    }

    #[test]
    fn nested_engine_notes_are_localized_without_rewriting_paths() {
        let _language = Language::En.enter();
        assert_eq!(
            diagnostic("部分页面保留为图片。第 2 页：传真图像不完整"),
            "Some pages were kept as images. Page 2: Incomplete fax image"
        );
        assert_eq!(
            diagnostic("第 1、3 页等 15 页没有提取出内容。若原文有字，可按页重新识别。"),
            "No content extracted from pages 1, 3 (15 pages in total). If they contain text, run OCR on those pages."
        );
        assert_eq!(
            diagnostic("无法打开 传真图像不完整"),
            "Cannot open 传真图像不完整"
        );
    }

    #[test]
    fn cached_causes_follow_the_display_language() {
        let error = std::thread::spawn(|| {
            ErrorChain::from(anyhow::anyhow!("disk: C:/设置.md").context("找不到图片文件"))
        })
        .join()
        .unwrap();
        assert_eq!(error.to_string(), "找不到图片文件: disk: C:/设置.md");
        let _language = Language::En.enter();
        assert_eq!(error.to_string(), "Image file not found: disk: C:/设置.md");
        let reason = diagnostic("未能完整读取 UTF-16 LE (无 BOM) 文稿 C:/无 BOM.md");
        assert!(reason.contains("UTF-16 LE (no BOM)") && reason.contains("C:/无 BOM.md"));
    }

    #[test]
    fn engine_templates_use_consecutive_slots_in_the_source() {
        let slots = regex::Regex::new(r"\{[0-9]+\}").unwrap();
        for key in ENGINE.keys() {
            for (index, slot) in slots.find_iter(key).enumerate() {
                assert_eq!(slot.as_str(), format!("{{{index}}}"), "{key}");
            }
        }
    }
}
