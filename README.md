<img src="assets/app-icon/studio-fox.png" width="96" alt="蓝底白狐">

# PhotoCraft Station

PhotoCraft Station 是 Patchy Station 的姊妹项目。我把 AI 发牌手、一步（OneStep）、快速导出等常用功能移植到以 Rust 开发的 PhotoCraft 上，让大家在不同的技术底座上沿用熟悉的 PSD 修图工作流。

[下载 PhotoCraft Station](https://github.com/cybershenyi/PhotoCraft-Station/releases) · [Patchy Station](https://github.com/cybershenyi/Patchy-Station)

## 0.3.0 · 蓝底白狐

PhotoCraft Studio 现更名为 PhotoCraft Station。macOS 使用系统钥匙串保存选定的 API 密钥，Windows 仅在当前会话中使用密钥。

- 从画布中央打开最近项目或浏览文件夹，在左侧「一步」 切换素材。
- 点击 PSD 标签内的铅笔改名。滚轮缩放画面，按住鼠标中键拖动画布。
- 在独立的「AI发牌手」窗口为多个模型设置同一组参考图和提示词。使用在线模型前请先检查服务商配置，提交的图像和提示词会发送给对应服务商。
- 在交付设置中选择成品和归档目录。使用 F12 快速导出，或按 F10 保存、导出并关闭。

[更新日志](RELEASE-HISTORY.md) · [上游项目介绍与构建说明](README.upstream.md)

本项目基于 ArtCraft 的 PhotoCraft 开发，保留上游作者署名和 [MIT](LICENSE-MIT) / [Apache-2.0](LICENSE-APACHE) 许可。图标及第三方素材遵循各自许可。

## 平台与构建

- macOS 15 及以上的 Apple Silicon 机型使用 DMG。Windows x64 解压整个 ZIP 后运行 photocraft.exe，保留同级的辅助程序。
- 文字识别使用系统服务。Windows 需要安装对应语言的 OCR 组件，识别结果不包含 Mac 版的字体匹配。内嵌网易云电台仅在 macOS 提供，Windows 支持本地音乐与 HTTPS 音频直链。
- 构建需要仓库指定的 Rust 工具链。将 [craft-i18n](https://github.com/storytold/craft-i18n) 检出到 craft-i18n.rev 指定的提交，把 CRAFT_I18N_DIR 指向检出目录。在 macOS 上使用 Xcode 和 tools/pcstudio/build-mac.sh，在 Windows 上使用带 Windows SDK 的 x64 Native Tools 命令提示符运行 tools\pcstudio\build-windows.cmd。
