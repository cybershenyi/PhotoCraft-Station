<img src="assets/app-icon/studio-fox.png" width="96" alt="蓝底白狐">

# PhotoCraft Station

我把 AI 发牌手、一步（OneStep）、快速导出等常用功能移植到以 Rust 开发的 PhotoCraft 上，让大家在不同的技术底座上沿用熟悉的 PSD 修图工作流。

[下载最新版](https://github.com/cybershenyi/PhotoCraft-Station/releases/latest) · [更新日志](RELEASE-HISTORY.md) · [StationBench](https://github.com/cybershenyi/StationBench)

## 从一张 PSD 到交付

我经常需要在同一张照片上试几种修法，再把选好的版本交付出去。PhotoCraft Station 把选区、模型对比、分层修改和导出放在同一个工作区里。

1. **找图和切图**　从欢迎页打开最近项目，把常用目录固定在文件夹栏。打开多份文档时，点左侧「一步」里的缩略图就能切换。最近保存的 PSD 在左侧工具栏底部。
2. **圈出要改的地方**　滚轮缩放，中键拖动画布。比如要清理背景杂物，可以先框住杂物，再打开「AI发牌手」，选好模型，输入“去掉选区内的杂物，保留墙面的纹理和光影”。
3. **对比不同模型的结果**　多个模型共用提示词和参考图，结果分别放在独立图层。切换图层可见性，挑出合适的版本。想换个范围时，直接回画布重画选区，完成后已打开的发牌手会回到前台。
4. **保存和交付**　先在「交付设置」里选好导出和归档目录。想继续修图就按 **F12** 快速导出，确认完成后按 **F10** 保存、导出并关闭。只想交付某个图层时，点图层筛选行右侧的导出按钮。

> 使用在线 AI 前，请在 API 配置里确认服务商和模型。提交时，输入图像、参考图和提示词会发送给所选服务商。选区扩展和周围像素设置会影响发送范围。涉及客户照片时，请先核对预览和授权。各服务商可能单独计费。

## 致谢与许可

感谢 [PhotoCraft](https://github.com/storytold/photocraft) 和 [Patchy](https://github.com/SethRobinson/Patchy) 的作者与贡献者。两个 Station 项目有各自的底层实现，PSD 兼容性和部分工具的表现也会有差异。处理重要文件时，建议保留原件，用副本检查文字、智能对象和滤镜效果。

[上游项目介绍与构建说明](README.upstream.md)

本项目基于 ArtCraft 的 PhotoCraft 开发，保留上游作者署名和 [MIT](LICENSE-MIT) / [Apache-2.0](LICENSE-APACHE) 许可。图标及第三方素材遵循各自许可。

## 相同的常用功能，不同的技术底座

我还维护着另一款开源修图工具 [Patchy Station](https://github.com/cybershenyi/Patchy-Station)，基于 Patchy（C++ / Qt） 开发。两边都有「一步」「大爆炸」「AI 发牌手」和快速导出，常用的修图流程可以沿用。两个项目由我同步维护，感兴趣的话，欢迎[下载体验](https://github.com/cybershenyi/Patchy-Station/releases/latest)。
