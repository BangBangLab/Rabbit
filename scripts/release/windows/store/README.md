# Microsoft Store 送审包

从 Rabbit 1.0.4 起，`Store.ps1` 可以将同版本 Windows 便携 ZIP 转成独立的未签名 MSIX。它只在本机生成送审文件，不安装应用、证书或上传附件。GitHub 和 Gitee 的常规发布流程保持不变。

## 本机演练

使用 Windows、PowerShell 7.2 以上版本和带 MakeAppx 的 [Windows SDK](https://developer.microsoft.com/windows/downloads/windows-sdk/)。检出要打包的发行标签，将 GitHub 正式版的 Windows ZIP 和原始 `SHA256SUMS.txt` 放在同一个目录。先对照 GitHub Release 的摘要核实清单来源。下面的命令在仓库根目录运行。

```powershell
$zip = './dist/v1.0.4/Rabbit-1.0.4-windows-amd64.zip'
./scripts/release/windows/Store.ps1 -Archive $zip -TestOnly
```

脚本从已安装的 SDK 中查找 MakeAppx，也可传入 `-MakeAppx 'C:\…\makeappx.exe'`。它会校验 ZIP 的 SHA-256、程序版本和架构、字体、模型及许可，生成图标和清单，调用 MakeAppx 打包、解包并逐文件核对。演练产物位于 `.work/store-test/`，使用专用测试标识，只用于验证打包。无需关闭安全防护或安装测试证书。

## 首次提交

1. 在 [Partner Center](https://learn.microsoft.com/windows/apps/publish/partner-center/open-a-developer-account) 注册个人开发者，完成身份验证并预留产品名称。选择 MSIX 包提交。按“产品标识”页面原样填写下面的身份字段，显示名称须与预留名称一致。
2. 将三个正式 ZIP 放在同一目录，运行下列命令。用新版发行包时，将 `$version` 和检出的标签一起更新。

```powershell
$version = '1.0.4'
$product = @{
    IdentityName = Read-Host 'Package/Identity/Name'
    Publisher = Read-Host 'Package/Identity/Publisher'
    PublisherDisplayName = Read-Host 'Package/Properties/PublisherDisplayName'
    DisplayName = Read-Host 'Reserved product name'
}
foreach ($arch in 'amd64','x86','arm64') {
    $zip = "./dist/v$version/Rabbit-$version-windows-$arch.zip"
    ./scripts/release/windows/Store.ps1 -Archive $zip @product
}
```

3. 在 `dist/store/v1.0.4/` 核对三份 MSIX 及本机摘要。商店包使用 x64、x86、ARM64，清单声明的最低系统版本为 Windows 10 1809。ARM64 建议使用 Windows 11，各架构均需可用的 OpenGL 驱动。版本号末位留给商店，例如 `1.0.4.0`。后续提交递增前三段，保留相同身份。
4. 在 Partner Center 上传 MSIX，填写商店说明、隐私政策和分级。解释 `runFullTrust` 用于原生 Win32 编辑器、读写用户选择的文件及本地转换。在线图片需用户开启，OCR 在本机运行。准备测试说明并通过认证后，使用商店分发的版本验证启动、打开 `.md` 和 `.markdown`、保存副本、更新和卸载。

Windows 包身份会让 Rabbit 停用独立更新程序，检查更新时转到 Microsoft Store。文件关联由包清单声明，用户在系统设置中选择默认程序。

## 签名范围

微软为通过商店认证并分发的 MSIX 签名。该签名不会转移到独立下载的 EXE 或 MSI，也不能保证安全软件永不提示。先完成商店提交并取得 Store ID，才可以评估 [JasonWei512 的工具](https://github.com/JasonWei512/Upload-Microsoft-Store-MSIX-Package-to-GitHub-Release) 取回已签名的包。再次分发前需核对商店条款、包身份、版本、架构和微软签名。不要把演练包或未签名送审包附到公开发行页。

参阅 [Microsoft 代码签名选项](https://learn.microsoft.com/windows/apps/package-and-deploy/code-signing-options)、[包要求](https://learn.microsoft.com/windows/apps/publish/publish-your-app/msix/app-package-requirements)与[商店政策](https://learn.microsoft.com/windows/apps/publish/store-policies)。
