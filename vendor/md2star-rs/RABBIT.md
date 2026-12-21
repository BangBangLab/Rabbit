# Rabbit 的本地补丁

本目录保留 [md2star-rs 0.5.0](https://crates.io/crates/md2star-rs/0.5.0) 的 Rust 源码、Cargo 清单、说明、模板和 Apache 2.0 许可。上游作者 Warith HARCHAOUI。仅作为 Rabbit 的库依赖使用，关闭默认特性。

- `src/reader.rs` 添加带嵌套深度和元素数限制的入口。重复标题按下一可用后缀编号，允许数字开头的标题，识别不同大小写的 Mermaid 围栏。限制异常 YAML 元数据。
- `src/resources.rs` 在 Rabbit 的离线模式下只接受已解析的内嵌图片，阻止元数据等绕过项目对本地目录的限制。
- `src/docx/mod.rs` 使用 Word 原生字段表示高亮、下划线、段落底边线与手动分页，任务项使用可勾选的复选框控件与独立的列表样式，并按链接协议筛选文档外部关系。以 Office 兼容性命名空间的可忽略属性标明代码语言、自动表头加粗、脚注标签、分隔线与原公式的 TeX 写法。
- `src/docx/math.rs` 限制嵌套深度，过深的公式保留剩余文本并产生警告。矩阵和对齐公式中的空单元格使用保留空格，防止 LibreOffice 遗失整行。
- `src/options.rs` 和 `src/docx/mod.rs` 增加可选代码配色接口，按 UTF-8 字节边界写入原生 Word 文本颜色。
- `src/options.rs` 和 `src/docx/mod.rs` 增加可选合并单元格表格回调，写入原生 Word `<w:gridSpan>` 与 `<w:vMerge>` 表格。
- `src/docx/mod.rs` 在自动目录标记的位置插入带缓存链接的 Word 目录域。

未包含上游的集成测试与文档截图。修改由 Rabbit 项目维护。
