# 第三方组件

`THIRD-PARTY.txt` 根据当前 Windows x64 的 Cargo 依赖图生成。文中编号对应附录的完整许可。源代码中修改过的第三方库保留上游许可和修改说明。Rabbit 自身的代码与这些第三方组件分开管理。

- STIX Two Math 使用 SIL Open Font License 1.1。dvips 色名表的来源和变更声明见附录中 latex-rust 的 NOTICE，原始许可见 `LPPL.txt`，表格连同文件头保存在 `dvipsnames.tsv`。
- egui 的字体通知和许可见附录。Phosphor 图标按 [MIT 许可](https://github.com/phosphor-icons/web/blob/master/LICENSE) 分发。
- adobe-cmap-parser、type1-encoding-parser 和 pdf-extract 在上游清单标注 MIT。发行包没有独立许可文件，`pdf-readers-MIT.txt` 根据其清单列出的作者和标准 MIT 文本整理。
- OCR 模型的出处和校验方式见 [模型说明](../models/README.md)。
