# 第三方组件

Rabbit 自有代码采用 [MIT + No Capture 许可证（MITNC-1.1）](../LICENSE)。[THIRD-PARTY.txt](THIRD-PARTY.txt) 在源码仓库中以 Windows x64 为例，发行包会根据各自目标平台的 Cargo 依赖图单独生成。文中编号对应附录的完整许可。源代码中修改过的第三方库保留上游许可和修改说明。

- STIX Two Math 使用 SIL Open Font License 1.1。dvips 色名表的来源和变更声明见附录中 latex-rust 的 NOTICE，原始许可见 `LPPL.txt`，表格连同文件头保存在 `dvipsnames.tsv`。
- egui 的字体通知和许可见附录。Phosphor 图标按 [MIT 许可](https://github.com/phosphor-icons/web/blob/master/LICENSE) 分发。
- adobe-cmap-parser、type1-encoding-parser 和 pdf-extract 在上游清单标注 MIT。发行包没有独立许可文件，`pdf-readers-MIT.txt` 根据其清单列出的作者和标准 MIT 文本整理。
- macOS 组件 objc2、block2、dispatch 等的作者和仓库见对应条目。[MIT 许可正文](objc2-MIT.txt) 取自 [objc2 上游仓库](https://github.com/madsmtm/objc2/blob/5237cbf081d04ef75a1f6a207b4018e7c1ae7438/LICENSE.txt)，各版本的授权声明见相应的 Cargo 清单。
- 发行包包含未经修改的 [Noto Sans CJK SC Regular 和 Bold](https://github.com/notofonts/noto-cjk/tree/f8d157532fbfaeda587e826d4cd5b21a49186f7c/Sans/OTF/SimplifiedChinese)，按 SIL Open Font License 1.1 分发。字体与 `LICENSE` 在 `fonts` 目录。macOS 版位于 `Rabbit.app/Contents/Resources` 下。
- Windows 安装向导使用 WiX Toolset 5.0.2 的标准安装界面和引导程序。版权所有 © .NET Foundation 及贡献者，使用 [MS-RL](WiX-MS-RL.txt)。可获取[对应版本的完整源代码](https://github.com/wixtoolset/wix/archive/aa65968c419420d32e3e1b647aea0082f5ca5b78.zip)。
- OCR 模型来自 PaddlePaddle，详见 `models/README.md`，按 Apache 2.0 分发。
