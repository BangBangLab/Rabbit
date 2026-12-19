# 测试样本

这些样本均由本项目自行构造，用于让不同实现交叉验证转换器。测试在本地运行，无需安装生成样本的工具。

- `cells.xlsx` 由 openpyxl 生成，含数字格式、日期、无缓存公式、两张可见工作表和一张隐藏工作表。
- `cached.xlsx` 由 XlsxWriter 生成，`C3` 有公式 `=41+7` 和缓存值 48。
- `legacy.xls` 和 `items.ods` 分别由 xlwt 和 odfpy 生成，只有两行示例数据。
- `paper.tif` 由 Pillow 和 libtiff 编码，包含两页不同编号的中英文测试文字。页面宽 979 像素，使用 CCITT Group 4 压缩。
- `stripes.*` 是同一幅 23 × 7 像素条纹的原始压缩流，分别由 libtiff、OpenJPEG 和 jbig2enc 编码，供 PDF 解码单元测试检查每个像素。
