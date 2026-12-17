# GitHub Actions 手动构建 Windows 安装包

本仓库提供 .github/workflows/build-windows.yml，用于从选定分支手动构建 Windows 测试包。

## 运行前

- 先将包含该工作流的分支合并到仓库默认分支（当前为 dev）。GitHub 只会在默认分支中存在该文件时显示并允许手动触发 workflow_dispatch 工作流。
- 在仓库的 Settings → Actions → General 中确认 Actions 未被禁用。
- 不需要配置发布签名证书、SignPath Token 或 WINC_UPDATE_PRIVATE_KEY。

## 运行

1. 打开仓库的 Actions 页面。
2. 选择 **Build Windows (manual)**。
3. 点击 **Run workflow**，选择要构建的分支。
4. 选择 x64 或 arm64，然后启动工作流。
5. 等待构建完成，打开本次运行记录，在 Artifacts 区域下载 Winc-windows-... ZIP。

## 产物

每次运行生成三个文件：

- Winc-<version>-windows-<arch>-setup.exe：NSIS 安装程序。
- Winc-<version>-windows-<arch>.msi：MSI 安装程序。
- Winc-<version>-windows-<arch>-portable.zip：便携版。

同时包含 SHA256SUMS.txt 校验文件。Actions Artifact 保留 14 天。

## 限制

这是供分支验证和试用的未签名构建，不会创建 GitHub Release，也不会部署到 winc.si。Windows 可能显示 SmartScreen 或未知发布者警告。

由于此流程不注入更新签名私钥和更新通道，应用内自动更新不会启用。正式发布工作流仍负责签名、远程服务器资产、版本标签和 Draft Release；本工作流不会修改正式发布流程。
