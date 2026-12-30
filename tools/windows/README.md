# Windows 外部工具目录说明

本目录用于存放 Windows x64（`x86_64-pc-windows-msvc`）打包所需的内置外部工具：

- `ffmpeg.exe`、`ffprobe.exe`
- `deno/deno.exe`
- `yt-dlp/stable/yt-dlp.exe`
- `yt-dlp/nightly/yt-dlp.exe`

同时，`tools/bgutil-ytdlp-pot-provider/server/node_modules/` 也会一并打入安装包。

在 Windows 上可直接运行根目录脚本一键准备（若已放入自编译的 `ffmpeg.exe` / `ffprobe.exe` 将直接复用，否则自动下载）：

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/prepare-windows-tools.ps1
```

然后执行打包：

```powershell
npm.cmd run tauri:build:win:x64
```
