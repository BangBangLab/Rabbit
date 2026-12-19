# Rabbit 离线文字识别模型

打开扫描 PDF 或选择图片识字时，Rabbit 通过 Rust 的 qppocr 在本机加载 PP-OCRv6 small。正常打开 Markdown、渲染图表和转换文字 PDF 无需加载模型。应用不会联网下载模型，也不会上传文稿。

请保留与可执行文件同级的 `models/small/` 目录。macOS 应用将其放在 `Rabbit.app/Contents/Resources/` 下。若需要共享已校验的模型，可以把环境变量 `RABBIT_MODEL_DIR` 指向包含 `small` 子目录的文件夹。

## 来源与完整性

这些模型来自 PaddlePaddle 官方仓库，按 [Apache 2.0 许可](LICENSE-APACHE) 分发。权重只更改了文件名。识别字典从识别模型同版本配置的 `PostProcess.character_dict` 按原顺序导出为 UTF-8 文本，每行一项，保留所有空格和末尾换行，共 18,708 行。

| 文件 | 原始文件 | SHA-256 |
| --- | --- | --- |
| `small/det.onnx` | [文字检测](https://huggingface.co/PaddlePaddle/PP-OCRv6_small_det_onnx/blob/28fe5895c24fd108c19eb3e8479f4ab385fbfc62/inference.onnx) | `d73e0058b7a8086bbd57f3d10b8bcd4ff95363f67e06e2762b5e814fe9c9410e` |
| `small/rec.onnx` | [文字识别](https://huggingface.co/PaddlePaddle/PP-OCRv6_small_rec_onnx/blob/b8f84f0b80c529de40b4fbb3544b84fa7233a513/inference.onnx) | `5435fd747c9e0efe15a96d0b378d5bd157e9492ed8fd80edf08f30d02fa24634` |
| `small/dict.txt` | [识别字典配置](https://huggingface.co/PaddlePaddle/PP-OCRv6_small_rec_onnx/blob/b8f84f0b80c529de40b4fbb3544b84fa7233a513/inference.yml) | `b5f2bfe2bdd9448429e3e82b51c789775d9b42f2403d082b00662eb77e401c5d` |

扫描件会受到倾斜、分辨率、字体、印刷质量和页面布局影响。请对照原图检查专有名词、数字、表格、代码与公式。
