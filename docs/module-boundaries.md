# Module Boundaries

This project already has enough surface area that new work should follow explicit module
boundaries instead of continuing to grow `App.vue`, `useDownloaderApp.ts`, `download.rs`,
and `commands_recovered.rs`.

## Frontend

Target layering:

```text
src/
  app/                 app bootstrap and shell composition
  pages/               page assembly only
  features/            user-facing workflows
  entities/            task / preview / auth data models and pure transforms
  shared/              tauri clients, generic utilities, shared ui
```

Current shared Tauri clients:

- `src/shared/tauri/downloads.ts`
  - download task related Tauri calls
  - reduces direct `invoke(...)` usage inside `useDownloaderApp.ts`
- `src/shared/tauri/preview.ts`
  - preview, collection probing, clipboard, and runtime download preferences
- `src/shared/tauri/auth.ts`
  - Bilibili and YouTube auth status/login calls
- `src/shared/tauri/tools.ts`
  - tool update, update channel, mirror, and YouTube helper commands
- `src/shared/tauri/environment.ts`
  - environment and downloader capability checks
- `src/shared/tauri/filesystem.ts`
  - output directory and completed video opening commands

Next extractions:

- split `useDownloaderApp.ts` into:
  - `useTaskStore`
  - `usePreviewFlow`
  - `useDownloadFlow`
  - `useBiliAuth`
  - `useYoutubeAuth`
  - `useRuntimePreferences`
  - `useToolUpdater`
  - `useClipboardMonitor`

## Backend

Target layering:

```text
src-tauri/src/app/
  presentation/        tauri commands only
  application/         workflow orchestration
  domain/              rules, models, parsers, policies
  infrastructure/      process, http, storage, platform integration
```

Recommended split from current files:

- `commands.rs` / `commands_recovered.rs`
  - move toward `presentation/commands/*.rs`
- `download.rs`
  - split into process execution, output parsing, and download policies
- `auth.rs`
  - split into auth service, cookie persistence, and remote client modules
- `jobs_impl.rs`
  - currently compiled as the `jobs` module through `#[path = "jobs_impl.rs"]`
  - `jobs.rs` is a stale implementation copy and should not receive new behavior

## Rules

- Vue pages do not call Tauri directly when a shared client exists.
- Tauri commands should validate and delegate, not own business logic.
- Domain code should not depend on Tauri types.
- Shared constants such as task history limits must be defined once per layer.

## Immediate Follow-up

1. Split task state updates and event listeners into dedicated frontend composables.
2. Create backend `presentation/commands` modules and move registration there.
3. Break `download.rs` and `preview.rs` into smaller modules without changing runtime behavior.
4. Keep new Vue page work under `src/features/*`; the legacy `src/components` compatibility copies have been removed.
