<p align="center"><img src="assets/app-icon/studio-fox.png" width="104" alt="PhotoCraft Station 白狐图标"></p>
<h1 align="center">PhotoCraft Station</h1>
<p align="center">PhotoCraft Station 是我基于 ArtCraft 的 <a href="https://github.com/storytold/photocraft">PhotoCraft</a> 改进的开源图像编辑器。<br>由我独立维护，支持 <strong>Windows 和 macOS</strong>。</p>
<p align="center"><a href="https://github.com/cybershenyi/PhotoCraft-Station/releases/download/studio-v0.24.6.13/PhotoCraft-Station-0.24.6.13-macOS-arm64.dmg"><strong>下载 Mac 版（Apple 芯片）</strong></a>　 · 　<a href="https://github.com/cybershenyi/PhotoCraft-Station/releases/download/studio-v0.24.6.13/PhotoCraft-Station-0.24.6.13-windows-x64.zip"><strong>下载 Windows 版（x64）</strong></a>　 · 　<a href="https://github.com/cybershenyi/PhotoCraft-Station/releases">更新日志</a></p>

我在 PhotoCraft 原版基础上做了 **数十项改进**，解决了不少修图时反复碰到的痛点，也加了不少我自己用着特别爽的功能。很多优化藏在操作细节里，有些功能则有了它的名字，比如「AI发牌手」「大爆炸」和 一步（OneStep）（大量灵感来源于 SmartisanOS）。

![PhotoCraft Station 工作区、AI 图像工具与 AI 发牌手](docs/images/station-workspace.png)

## 工作区与图层

- **一步（OneStep）**　缩略图切换文档、跨文档复制图层，支持左侧、右侧或底部停靠。
- **图钉**　置顶参考图，支持粘贴、拖入和独立旋转。
- **图层管理**　跨组移动图层，批量调整不透明度、删除图层或复制为 SVG。

## 文字与排版

### 自动布局

把「报名」改成「报名参加摄影课」，按钮会跟着变宽。再改成「已满」，底板就会收回来，左右留白保持不变。

- **做一个自适应按钮**　画一个矩形或圆角矩形，在上面打字。退出文字编辑，同时选中文字层和矩形形状层，按 <kbd>Shift</kbd> + <kbd>A</kbd>。以后只改文字就行，四边的内边距可以在「属性」面板里分别调整。
- **排一行标签或一列日程**　选中多个图层或组，按 <kbd>Shift</kbd> + <kbd>A</kbd>。软件会根据现有位置推断排列方向和间距，也可以在「属性」里切换横向、纵向，调整间距和对齐方式。
- **中间插一行**　在纵向自动布局里选中一行，按 <kbd>⌘</kbd> + <kbd>J</kbd>（Windows 用 <kbd>Ctrl</kbd> + <kbd>J</kbd>）。副本排在原行下方，后面的内容自动让位。拖动图层换序，画布也会跟着重排。

### 字体与段落

- **字体搜索与预览**　优先显示中文字体名，支持自定义联想关键词。鼠标划过候选字体，即可在画布上预览字形和字重。
- **局部文字编辑**　在画布上拖选部分文字，单独修改字体、字号和颜色。跨文字图层复制时保留分段样式。
- **字符样式**　支持上标、下标和文字抗锯齿设置，输入或粘贴星号时自动转为上标。
- **字距与行距**　可调节字距和中西文间距，行距可设为自动或固定值。
- **段落对齐**　支持左对齐、居中和右对齐。
- **文本框尺寸**　支持自动宽度、自动高度和固定尺寸。自动高度模式下，文字按固定宽度换行，文本框随内容增高。

## AI 修图与文字识别

- **AI 发牌手**　多个模型共用提示词和参考图，生成结果分别放入独立图层。
- **AI 创作台**　多模型生成、候选图管理和批量置入。
- **局部修图**　支持多模型局部编辑，可设置选区扩展和周围像素的参考范围，调节边缘融合与深度融合。
- **大爆炸**　在「识字复制」中按行、词或单字复制，切到「原位快改」可直接点击画布上的文字，编辑后写入文字图层。

## 导出与交付

- **快速导出**　按 F12 导出成片，可直接从浮窗拖出。
- **多画板导出**　支持逐页批量导出和按画板边界单页裁切。
- **审稿水印**　自定义水印颜色，支持导入和导出水印样式。
- **自动归档**　F10 保存、导出并关闭文档，支持按月份和日期归档 PSD。

## 快捷键与自动化

- **Photoshop 快捷键与动作**　导入 .kys 快捷键和 .atn 动作文件，播放前可检查不支持的步骤。
- **批量命名**　根据 OCR 识别结果批量命名文档，支持修改前预览。

## 使用前的小提醒

- **处理重要 PSD**　建议保留原件，用副本检查字体、智能对象和滤镜效果。
- **使用在线 AI**　在「API 配置」中选择服务商和模型。提交前请核对图像范围，输入图像、参考图和提示词会发送给所选服务商。处理客户照片前请确认授权，服务商可能另行计费。

## 致谢与许可

感谢上游作者和所有贡献者。

[MIT](LICENSE-MIT) · [Apache-2.0](LICENSE-APACHE)　图标及第三方素材遵循各自许可。

## 另一个项目

我还维护着另一款开源修图工具 [Patchy Station](https://github.com/cybershenyi/Patchy-Station)，基于 Patchy（C++ / Qt） 开发。两边都有「一步」「大爆炸」「AI 发牌手」和快速导出，常用的修图流程可以沿用。两个项目由我同步维护，感兴趣的话，欢迎[下载体验](https://github.com/cybershenyi/Patchy-Station/releases/latest)。
