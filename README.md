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
