<img src="assets/app-icon/studio-fox.png" width="96" alt="蓝底白狐">

# PhotoCraft Station

PhotoCraft Station 是 Patchy Station 的姊妹项目。我把 AI 发牌手、一步（OneStep）、快速导出等常用功能移植到以 Rust 开发的 PhotoCraft 上，让大家在不同的技术底座上沿用熟悉的 PSD 修图工作流。

[下载最新版](https://github.com/cybershenyi/PhotoCraft-Station/releases/latest) · [更新日志](RELEASE-HISTORY.md) · [Patchy Station](https://github.com/cybershenyi/Patchy-Station) · [StationBench](https://github.com/cybershenyi/StationBench)

## 从一张 PSD 到交付

我经常需要在同一张照片上试几种修法，再把选好的版本交付出去。PhotoCraft Station 把选区、模型对比、分层修改和导出放在同一个工作区里。

1. **找图和切图**　从欢迎页打开最近项目，把常用目录固定在文件夹栏。打开多份文档时，点左侧「一步」里的缩略图就能切换。最近保存的 PSD 在左侧工具栏底部。
2. **圈出要改的地方**　滚轮缩放，中键拖动画布。比如要清理背景杂物，可以先框住杂物，再打开「AI发牌手」，选好模型，输入“去掉选区内的杂物，保留墙面的纹理和光影”。
3. **对比不同模型的结果**　多个模型共用提示词和参考图，结果分别放在独立图层。切换图层可见性，挑出合适的版本。想换个范围时，直接回画布重画选区，完成后已打开的发牌手会回到前台。
4. **保存和交付**　先在「交付设置」里选好导出和归档目录。想继续修图就按 **F12** 快速导出，确认完成后按 **F10** 保存、导出并关闭。只想交付某个图层时，点图层筛选行右侧的导出按钮。

> 使用在线 AI 前，请在 API 配置里确认服务商和模型。提交时，输入图像、参考图和提示词会发送给所选服务商。选区扩展和周围像素设置会影响发送范围。涉及客户照片时，请先核对预览和授权。各服务商可能单独计费。

## 0.3.0 · 蓝底白狐

PhotoCraft Studio 从这一版起更名为 **PhotoCraft Station**，启用蓝底白狐图标。

- **工作区**　欢迎页保留文档标签，右上角可以调整缩放、主题和语言，查看暂存盘可用空间。右键点击顶部常用工具可切换为「仅显示图标」。
- **文字**　编辑文字时切换对齐方式，再输入数字仍会写进文本。要给文档改名，点标签内的铅笔。
- **审稿**　画布右上角可以切换对比视图。发送预览前，可从顶部工具栏调整审稿水印或压缩局部画质。

## 安装与平台差异

| 平台 | 安装方式 | API 密钥 |
| --- | --- | --- |
| macOS 15 及以上 · Apple Silicon | 打开 DMG，将应用拖到“应用程序” | 可选择保存到系统钥匙串 |
| Windows x64 | 完整解压 ZIP，保留同级辅助程序，运行 `photocraft.exe` | 仅当前会话有效 |

若提示缺少 VCRUNTIME140.dll，请安装 [Microsoft Visual C++ x64 运行库](https://aka.ms/vs/17/release/vc_redist.x64.exe)。

文字识别使用系统服务。Windows 需要安装对应语言的 OCR 组件，识别结果暂不匹配字体。内嵌网易云电台仅在 macOS 提供，Windows 支持本地音乐与 HTTPS 音频直链。

## StationBench · 五款编辑器处理同一份 PSD 需要多久？

Apple M1 Pro · 16 GB · macOS 15.8.1。用同一份 4000 × 3000 的分层 PSD（Dolomiti 1.0）轮换测试顺序，跑五轮。表中为各项耗时的中位数，单位为毫秒，越低越快。

| 操作 | Patchy Station 1.57.98 | PhotoCraft Station 0.3.0 | Patchy 1.57 | PhotoCraft 0.24.6 | Adobe Photoshop 27.5.0 |
| --- | ---: | ---: | ---: | ---: | ---: |
| 打开 PSD | 846.0 | 470.7 | 2028.0 | 637.0 | 295.0 |
| 宽高缩至 75% | 1603.0 | 907.7 | 1228.0 | 455.9 | 351.0 |
| 另存分层 PSD | 518.0 | 733.8 | 492.0 | 1385.1 | 1074.0 |
| 拼合图像 | 264.0 | 141.6 | 261.0 | 144.2 | 9.0 |
| 高斯模糊 8 px | 290.0 | 150.5 | 276.0 | 120.2 | 30.0 |
| 导出 PNG | 1529.0 | 234.3 | 1494.0 | 227.7 | 605.0 |

2026-12-21 使用 StationBench 五应用开发版实测。Photoshop 用的是本机已安装的 27.5.0，未测最新版。各项按表中顺序连续执行，后一步处理前一步的结果，不计启动和校验时间。不同软件的自动化接口、缓存、图层处理和编码设置会影响耗时。输出通过文件检查，不代表画面逐像素一致。仅供这台 Mac 和该样本参考。

[查看五轮原始数据和样本校验值](https://github.com/cybershenyi/StationBench/blob/main/results/dolomiti-m1-pro-20261221.json)

## 从源码构建

构建需要仓库指定的 Rust 工具链。将 [craft-i18n](https://github.com/storytold/craft-i18n) 检出到 craft-i18n.rev 指定的提交，把 CRAFT_I18N_DIR 指向检出目录。在 macOS 上使用 Xcode 和 tools/pcstudio/build-mac.sh，在 Windows 上使用带 Windows SDK 的 x64 Native Tools 命令提示符运行 tools\pcstudio\build-windows.cmd。

## 致谢与许可

感谢 [PhotoCraft](https://github.com/storytold/photocraft) 和 [Patchy](https://github.com/SethRobinson/Patchy) 的作者与贡献者。两个 Station 项目有各自的底层实现，PSD 兼容性和部分工具的表现也会有差异。处理重要文件时，建议保留原件，用副本检查文字、智能对象和滤镜效果。

[上游项目介绍与构建说明](README.upstream.md)

本项目基于 ArtCraft 的 PhotoCraft 开发，保留上游作者署名和 [MIT](LICENSE-MIT) / [Apache-2.0](LICENSE-APACHE) 许可。图标及第三方素材遵循各自许可。
