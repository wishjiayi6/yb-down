import test from "node:test";
import assert from "node:assert/strict";
import {
  audioCodecPresetOptions,
  formatCompactVersion,
  formatToolUpdatePercent,
  normalizeBiliNamingToken,
  normalizeBiliNamingTokens,
  normalizeYoutubeNamingTokens
} from "../../src/features/settings/components/settingsPageHelpers";
import {
  normalizeBiliFailedRetryCount,
  normalizeBiliFailedRetryErrorTypes,
  normalizeContainerPresetForMediaMode,
  normalizeCustomThemePreset,
  normalizeDownloadNamingTemplates,
  normalizeResolutionPreset,
  normalizeVideoCodecPreset,
  normalizeYoutubeFailedRetryCount,
  normalizeYoutubeFailedRetryErrorTypes
} from "../../src/features/app/composables/appShellPreferencesStorage";
import { isRetryableToolUpdateError } from "../../src/features/downloader/composables/useDownloaderToolUpdates";

test("settingsPageHelpers format versions, percentages, and AAC label accurately", () => {
  assert.equal(formatCompactVersion("2025.03.31-nightly"), "2025.03.31");
  assert.equal(formatCompactVersion("  n7.1  "), "n7.1");
  assert.equal(formatCompactVersion(""), "");

  assert.equal(formatToolUpdatePercent(0), "0");
  assert.equal(formatToolUpdatePercent(0.5), "0.5");
  assert.equal(formatToolUpdatePercent(0.25), "0.25");
  assert.equal(formatToolUpdatePercent(5.0), "5");
  assert.equal(formatToolUpdatePercent(5.4), "5.4");
  assert.equal(formatToolUpdatePercent(88.7), "89");
  assert.equal(formatToolUpdatePercent(150), "100");
  assert.equal(formatToolUpdatePercent(-5), "0");

  assert.deepEqual(audioCodecPresetOptions, [{ value: "aac", label: "AAC" }]);
});

test("naming token normalizers strip removed tokens and respect single vs collection rules", () => {
  assert.equal(normalizeBiliNamingToken("视频分类"), null);
  assert.equal(normalizeBiliNamingToken("任务名称"), null);
  assert.equal(normalizeBiliNamingToken("分P/单集标题"), "单集标题");
  assert.equal(normalizeBiliNamingToken("集合ID/系列ID"), "集合ID");

  assert.deepEqual(
    normalizeBiliNamingTokens(["视频分类", "视频标题", "分P/单集标题"], "fileName", "single"),
    ["视频标题"]
  );
  assert.deepEqual(
    normalizeBiliNamingTokens(["合集标题", "发布时间", "集合ID/系列ID"], "outerFolder", "collection"),
    ["合集标题", "集合ID"]
  );
  assert.deepEqual(
    normalizeYoutubeNamingTokens(["任务名称", "视频标题", "视频 ID"]),
    ["视频标题", "视频 ID"]
  );
});

test("appShellPreferencesStorage normalizers sanitize presets, retry rules, and templates", () => {
  assert.equal(normalizeContainerPresetForMediaMode("audio", "mp4"), "m4a");
  assert.equal(normalizeContainerPresetForMediaMode("audio", "mp3"), "mp3");
  assert.equal(normalizeContainerPresetForMediaMode("video", "mp3"), "mp4");
  assert.equal(normalizeContainerPresetForMediaMode("av", "mkv"), "mkv");

  assert.equal(normalizeResolutionPreset("4k"), "4k");
  assert.equal(normalizeResolutionPreset("invalid"), undefined);

  assert.equal(normalizeVideoCodecPreset("h265"), "vp9");
  assert.equal(normalizeVideoCodecPreset("av1"), "av1");
  assert.equal(normalizeVideoCodecPreset("unknown"), undefined);

  assert.equal(normalizeCustomThemePreset("ocean"), "ocean");
  assert.equal(normalizeCustomThemePreset("not-a-theme"), "aurora");

  assert.equal(normalizeBiliFailedRetryCount("5"), "5");
  assert.equal(normalizeBiliFailedRetryCount("9"), "3");
  assert.deepEqual(
    normalizeBiliFailedRetryErrorTypes(["chunk-read-failed", "bogus", "chunk-read-failed"]),
    ["chunk-read-failed"]
  );
  assert.equal(normalizeBiliFailedRetryErrorTypes(["bogus"]).length, 6);

  assert.equal(normalizeYoutubeFailedRetryCount("3"), "3");
  assert.equal(normalizeYoutubeFailedRetryCount("2"), "1");
  assert.deepEqual(normalizeYoutubeFailedRetryErrorTypes(["http-429", "invalid"]), ["http-429"]);
  assert.deepEqual(normalizeYoutubeFailedRetryErrorTypes([]), ["http-429", "http-403"]);

  assert.equal(normalizeDownloadNamingTemplates(null), undefined);
  const templates = normalizeDownloadNamingTemplates({
    autoTruncate: false,
    bili: {
      outerFolder: {
        single: ["任务名称", "视频标题"],
        collection: ["发布时间", "合集标题"]
      }
    },
    youtube: {
      fileName: ["任务名称", "视频标题"]
    }
  });
  assert.ok(templates);
  assert.deepEqual(templates.bili.outerFolder.single, ["视频标题"]);
  assert.deepEqual(templates.bili.outerFolder.collection, ["合集标题"]);
  assert.deepEqual(templates.youtube.fileName.single, ["视频标题"]);
  assert.equal(templates.autoTruncate, false);
});

test("isRetryableToolUpdateError classifies macOS and network update errors", () => {
  assert.equal(isRetryableToolUpdateError("Connection reset by peer (os error 54)"), true);
  assert.equal(isRetryableToolUpdateError("request timed out downloading deno"), true);
  assert.equal(isRetryableToolUpdateError("当前系统暂不支持自动安装 ffmpeg"), false);
  assert.equal(isRetryableToolUpdateError("404 Not Found"), false);
  assert.equal(isRetryableToolUpdateError("yt-dlp 正在被占用，请稍后重试"), false);
  assert.equal(isRetryableToolUpdateError("API rate limit exceeded"), false);
});
