//! Convert the body of a balanced environment without expanding commands.
use super::Reader;
use crate::convert::latex::{arg, code, env_body, group, language, table};
use anyhow::Result;
use std::fmt::Write as _;

impl Reader {
    pub(super) fn environment(
        &mut self,
        s: &mut &str,
        d: usize,
        in_list: bool,
        code_hint: &mut Option<&str>,
        out: &mut String,
    ) -> Result<()> {
        let Some(env) = arg(s) else {
            out.push_str(r"\begin");
            return Ok(());
        };
        let Some(mut body) = env_body(s, env) else {
            write!(out, "\\begin{{{env}}}")?;
            return Ok(());
        };
        let nested_list = in_list && matches!(env, "enumerate" | "itemize" | "description");
        if nested_list {
            out.truncate(out.trim_end().len());
            out.push('\n');
        } else {
            out.push_str("\n\n");
        }
        match env.trim_end_matches('*') {
            "itemize" | "enumerate" | "description" => {
                let nested = self.parse(body, d + 1, Some(env == "enumerate"))?;
                out.push_str(nested.trim());
            }
            "quote" | "quotation" | "verse" => {
                for line in self.parse(body, d + 1, None)?.trim().lines() {
                    writeln!(out, "> {line}")?;
                }
            }
            "verbatim" | "Verbatim" | "RabbitCode" | "lstlisting" | "minted" | "Highlighting" => {
                let opt = if matches!(env, "verbatim" | "verbatim*" | "RabbitCode")
                    || body.starts_with('\n')
                {
                    ""
                } else {
                    group(&mut body, '[', ']').unwrap_or("")
                };
                let lang = if env == "minted" {
                    arg(&mut body).and_then(language)
                } else if env.starts_with("lstlisting") {
                    opt.split(',').find_map(|item| {
                        let (key, value) = item.split_once('=')?;
                        key.trim()
                            .eq_ignore_ascii_case("language")
                            .then(|| language(value))
                            .flatten()
                    })
                } else {
                    code_hint.take()
                }
                .unwrap_or_default();
                let decoded;
                if env == "Highlighting"
                    || (env == "Verbatim" && opt.contains("commandchars") && body.contains(r"\PY"))
                {
                    decoded = code::highlighted(body, 0)?;
                    body = &decoded;
                }
                let code = body.strip_prefix('\n').unwrap_or(body);
                let code = code.strip_suffix('\n').unwrap_or(code);
                writeln!(out, "{}", crate::convert::code_block(code, lang))?;
            }
            "align" | "alignat" | "gather" | "multline" | "eqnarray" => {
                let kind = if env.starts_with("gather") {
                    "gathered"
                } else {
                    "aligned"
                };
                writeln!(
                    out,
                    "$$\n\\begin{{{kind}}}\n{}\n\\end{{{kind}}}\n$$",
                    body.trim()
                )?;
            }
            "equation" | "displaymath" | "math" => writeln!(out, "$$\n{}\n$$", body.trim())?,
            "tabular" | "tabularx" | "longtable" | "xltabular" => out.push_str(&table::read(
                self,
                body,
                matches!(env, "tabularx" | "tabular*" | "xltabular"),
                d,
            )?),
            "center" | "figure" | "abstract" | "table" | "flushleft" | "flushright"
            | "document" | "Shaded" => out.push_str(self.parse(body, d + 1, None)?.trim()),
            _ => write!(out, "\\begin{{{env}}}{body}\\end{{{env}}}")?,
        }
        out.push_str("\n\n");
        Ok(())
    }
}
