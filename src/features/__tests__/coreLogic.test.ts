import assert from "node:assert/strict";
import test from "node:test";
import {
  resolveResolutionPresetValue,
  resolveVideoCodecPresetValue
} from "../downloader/composables/downloadDialogOptionResolvers";
import {
  resolveAutoConcurrentFragments,
  resolveBiliCdnHost,
  resolveConcurrentFragments
} from "../downloader/composables/previewFlowRequestBuilders";
import { isRetryableToolUpdateError } from "../downloader/composables/useDownloaderToolUpdates";
import {
  biliFailedRetryErrorTypeOptions,
  isPostDownloadAssetStageMessage,
  normalizeFragmentSettingValue,
  youtubeCollectionPacingOptions,
  youtubeFailedRetryErrorTypeOptions
} from "../progress/constants/progressPageOptions";

test("resolveResolutionPresetValue falls back to closest resolution <= target", () => {
  const options = [
    { value: "2160", label: "4K (2160p)" },
    { value: "720", label: "720p" },
    { value: "480", label: "480p" }
  ];
  assert.equal(resolveResolutionPresetValue("1080p", options), "720");
  assert.equal(resolveResolutionPresetValue("4k", options), "2160");
  assert.equal(resolveResolutionPresetValue("highest", options), "2160");
});

test("resolveVideoCodecPresetValue matches av01 / AV1 codec presets", () => {
  const options = [
    { value: "avc1", label: "H.264" },
    { value: "av01", label: "AV1" }
  ];
  assert.equal(resolveVideoCodecPresetValue("av1", options), "av01");
  assert.equal(resolveVideoCodecPresetValue("h264", options), "avc1");
});

test("resolveConcurrentFragments caps yt-dlp auto fragments at 8 and respects manual settings", () => {
  assert.equal(resolveAutoConcurrentFragments(10 * 1024 * 1024), 0);
  assert.equal(resolveAutoConcurrentFragments(50 * 1024 * 1024), 4);
  assert.equal(resolveAutoConcurrentFragments(2 * 1024 * 1024 * 1024), 8);

  const ytUrl = "https://www.youtube.com/watch?v=dQw4w9WgXcQ";
  const biliUrl = "https://www.bilibili.com/video/BV1xx411c7mD";

  const autoSettings = {
    biliParseMode: "official" as const,
    biliDirectConcurrentFragments: "auto" as const,
    ytDlpConcurrentFragments: "auto" as const
  };
  assert.equal(
    resolveConcurrentFragments(autoSettings, ytUrl, "official", 2 * 1024 * 1024 * 1024),
    8
  );
  assert.equal(
    resolveConcurrentFragments(autoSettings, biliUrl, "official", 2 * 1024 * 1024 * 1024),
    undefined
  );

  const manualSettings = {
    biliParseMode: "official" as const,
    biliDirectConcurrentFragments: 4 as const,
    ytDlpConcurrentFragments: 0 as const
  };
  assert.equal(resolveConcurrentFragments(manualSettings, ytUrl, "official"), 0);
  assert.equal(resolveConcurrentFragments(manualSettings, biliUrl, "official"), 4);
});

test("resolveBiliCdnHost returns expected CDN host per mode", () => {
  assert.equal(
    resolveBiliCdnHost({
      biliCdnMode: "default",
      biliCommercialCdnHost: "upos-sz-mirrorcos.bilivideo.com",
      biliCustomCdnHost: ""
    }),
    undefined
  );
  assert.equal(
    resolveBiliCdnHost({
      biliCdnMode: "commercial",
      biliCommercialCdnHost: "upos-sz-mirrorcos.bilivideo.com",
      biliCustomCdnHost: ""
    }),
    "upos-sz-mirrorcos.bilivideo.com"
  );
  assert.equal(
    resolveBiliCdnHost({
      biliCdnMode: "custom",
      biliCommercialCdnHost: "",
      biliCustomCdnHost: "  upos-sz-mirrorhw.bilivideo.com  "
    }),
    "upos-sz-mirrorhw.bilivideo.com"
  );
});

test("isRetryableToolUpdateError distinguishes transient network errors from permanent failures", () => {
  assert.equal(isRetryableToolUpdateError("connection timed out"), true);
  assert.equal(isRetryableToolUpdateError("connection reset by peer"), true);
  assert.equal(isRetryableToolUpdateError("HTTP 404 Not Found"), false);
  assert.equal(isRetryableToolUpdateError("HTTP 403 rate limit exceeded"), false);
  assert.equal(isRetryableToolUpdateError("未找到 yt-dlp.exe 安装包"), false);
  assert.equal(isRetryableToolUpdateError("无法替换 ffmpeg.exe，文件正在被占用"), false);
  assert.equal(isRetryableToolUpdateError("Deno 已更新，但重启 bgutil provider 失败"), false);
});

test("progressPageOptions helpers and option tables remain valid", () => {
  assert.equal(normalizeFragmentSettingValue(1), "0");
  assert.equal(normalizeFragmentSettingValue("auto"), "auto");
  assert.equal(normalizeFragmentSettingValue(8), "8");

  assert.equal(isPostDownloadAssetStageMessage("正在下载字幕"), true);
  assert.equal(isPostDownloadAssetStageMessage("正在下载视频 45%"), false);

  assert.equal(biliFailedRetryErrorTypeOptions.length, 6);
  assert.deepEqual(
    youtubeFailedRetryErrorTypeOptions.map((item) => item.value),
    ["http-429", "http-403"]
  );
  assert.deepEqual(
    youtubeCollectionPacingOptions.map((item) => item.value),
    ["steady", "balanced", "burst"]
  );
});
