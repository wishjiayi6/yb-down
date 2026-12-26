# macOS 外部工具目录说明

本目录结构如下：
- `yt-dlp/{stable,nightly}/yt-dlp`：Universal（`arm64 + x86_64`）双架构共用
- `arm64/`：Apple Silicon（M1 / M2 / M3 / M4，`aarch64-apple-darwin`）
- `x64/`：Intel Mac（`x86_64-apple-darwin`）

每个架构目录下应包含：
- `ffmpeg`、`ffprobe`
- `deno/deno`
- `bgutil-ytdlp-pot-provider/server/node_modules/`

在 macOS 上可直接运行根目录脚本一键准备并赋权：

```bash
bash scripts/prepare-macos-tools.sh arm64
bash scripts/prepare-macos-tools.sh x64
```

然后分别执行打包：

```bash
npm run tauri:build:mac:arm64
npm run tauri:build:mac:x64
```
