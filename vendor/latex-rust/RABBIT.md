# Rabbit 的本地补丁

上游为 [latex-rust 3.0.3](https://crates.io/crates/latex-rust/3.0.3)。保留 Rust 源文件、数据、字体及其原始授权和 NOTICE，移除了上游测试、基准、开发依赖和可选文档。请阅读 LICENSE-MIT、LICENSE-APACHE、NOTICE 和 fonts/stix-two-math/OFL.txt。

- `src/font/mod.rs` 支持从字体集合的首个字面读取度量，用惰性回调为 STIX 中缺失的字符选择系统字形。保留数学主字体的 MATH 表。
- `src/render/svg/{outline,render}.rs` 将回退字形按其自身的 em 单位排版并输出为矢量路径。回退字形的缓存只用于当前 SVG，防止跨字体使用相同的字形编号。
- 此修改只涵盖 Rabbit 使用的 SVG 接口。未变更上游的数学字体或颜色表，也不分发操作系统字体。
- 上游版权归 Jeffrey S Carr 等相应作者所有。Rabbit 的修改由本项目维护。
