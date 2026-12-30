# yb-down

这是一个基于 `Tauri + Vue 3 + Rust` 的桌面端视频下载器，主要面向 B 站和 YouTube 链接。下载核心复用 `yt-dlp` 和 `ffmpeg`，应用侧负责预览解析、任务队列、账号状态、运行时偏好和桌面端交互。

## 技术栈

- 前端：`Vue 3 + Vite + TypeScript`
- 桌面容器：`Tauri`
- 后端：`Rust`
- 下载执行：`yt-dlp`
- 媒体处理：`ffmpeg` / `ffprobe`

## 当前能力

- 输入 B 站或 YouTube 视频链接并发起下载
- 指定输出目录，留空则使用系统下载目录
- 支持单视频、合集/播放列表任务
- 支持音视频、仅音频、仅视频下载模式
- 支持分辨率、容器、音频质量、视频编码、音频编码、字幕、封面和弹幕选项
- 支持附加 `yt-dlp` 参数、代理、限速、并发下载和分片并发设置
- 支持 B 站二维码/短信登录状态检测，以及浏览器 Cookie 辅助下载
- 支持 YouTube Cookie 文件、浏览器 Cookie 和内置登录窗口 Cookie 同步
- 支持 `yt-dlp`、`ffmpeg` 工具检查和更新
- 实时显示解析进度、下载进度、速度、ETA 和日志
- 保留最多 10000 条下载历史，任务列表最多显示 200 条当前分组记录

## 依赖

在运行项目之前，请确保本机已安装：

1. `Node.js`
2. `Rust`
3. `yt-dlp`
4. `ffmpeg`（推荐安装，否则某些音视频合并/转码场景会失败）

Windows 下安装后，需要确保相关工具在系统 `PATH` 中可执行，或使用项目 `tools` 目录中的内置可执行文件。

## 启动

Windows：

```powershell
npm.cmd install
npm.cmd run tauri dev
```

macOS（需已安装 Xcode Command Line Tools、Rust、Node.js；建议 `brew install yt-dlp ffmpeg` 或在应用内更新 `yt-dlp` / `deno`）：

```bash
npm install
npm run tauri:dev:mac
```

## 打包

Windows（首次或工具缺失时可先运行 `scripts/prepare-windows-tools.ps1` 准备内置工具）：

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/prepare-windows-tools.ps1
npm.cmd run tauri:build:win:x64
```

macOS：

```bash
bash scripts/prepare-macos-tools.sh arm64
npm run tauri:build:mac:arm64

bash scripts/prepare-macos-tools.sh x64
npm run tauri:build:mac:x64
```

> 若分发未经过 Apple 公证的免费 `.dmg`，macOS 用户首次打开时若提示“已损坏”或“无法验证开发者”，在终端执行以下命令即可正常打开：
>
> ```bash
> xattr -cr /Applications/优哔Down.app
> ```

## 说明

- 下载核心优先复用成熟工具，应用内只在必要场景补充平台解析、队列控制和状态同步。
- 会员内容、年龄限制内容、部分合集/番剧或需要登录态的视频，通常需要有效 Cookie 或已同步的账号状态。
- `src-tauri/src/app/download.rs`、`preview.rs`、`auth.rs` 和前端 `useDownloaderApp.ts` 仍是主要复杂度集中点。新增功能前建议优先按 `docs/module-boundaries.md` 的边界继续拆分。
