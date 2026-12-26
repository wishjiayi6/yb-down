import test from "node:test";
import assert from "node:assert/strict";
import {
  extractSupportedClipboardUrl,
  isBilibiliBangumiSourceUrl,
  isBilibiliBangumiSpaceSourceUrl,
  isBilibiliFavoriteRootSourceUrl,
  isBilibiliFavoriteSourceUrl,
  isBilibiliPugvSpaceSourceUrl,
  isBilibiliSourceUrl,
  isBilibiliSpaceSourceUrl,
  isLikelyYoutubeCollectionUrl,
  isMatchedBilibiliCollectionEntry,
  isYoutubeChannelSourceUrl,
  isYoutubePlaylistSourceUrl,
  isYoutubeSourceUrl,
  resolveBilibiliSpaceDirectParseScope,
  resolveYoutubeChannelDirectParseScope
} from "../../src/features/downloader/utils/sourceUrls";
import {
  clearAllClipboardHistory,
  consumeInternalClipboardCopy,
  listClipboardHistory,
  markInternalClipboardCopy,
  recordClipboardHistory,
  removeClipboardHistory,
  shouldRecordClipboardHistory
} from "../../src/shared/clipboardHistory";

test("extractSupportedClipboardUrl extracts and sanitizes Bilibili and YouTube URLs", () => {
  assert.equal(
    extractSupportedClipboardUrl("看这个视频【https://www.bilibili.com/video/BV1xx411c7mD?p=2】，超好看！"),
    "https://www.bilibili.com/video/BV1xx411c7mD?p=2"
  );
  assert.equal(
    extractSupportedClipboardUrl("分享给你 https://b23.tv/abc123."),
    "https://b23.tv/abc123"
  );
  assert.equal(
    extractSupportedClipboardUrl("UP 主主页: https://space.bilibili.com/388272156/lists)"),
    "https://space.bilibili.com/388272156/lists"
  );
  assert.equal(
    extractSupportedClipboardUrl("Check out https://www.youtube.com/watch?v=dQw4w9WgXcQ!"),
    "https://www.youtube.com/watch?v=dQw4w9WgXcQ"
  );
  assert.equal(
    extractSupportedClipboardUrl("Short link: https://youtu.be/dQw4w9WgXcQ?si=test,"),
    "https://youtu.be/dQw4w9WgXcQ?si=test"
  );
  assert.equal(
    extractSupportedClipboardUrl("Mobile Bili: https://m.bilibili.com/video/BV1xx411c7mD"),
    "https://m.bilibili.com/video/BV1xx411c7mD"
  );
  assert.equal(
    extractSupportedClipboardUrl("YT Music: https://music.youtube.com/watch?v=abc123"),
    "https://music.youtube.com/watch?v=abc123"
  );
  assert.equal(
    extractSupportedClipboardUrl("Mobile YT: https://m.youtube.com/watch?v=abc123"),
    "https://m.youtube.com/watch?v=abc123"
  );
  assert.equal(extractSupportedClipboardUrl("   "), "");
  assert.equal(extractSupportedClipboardUrl("https://example.com/video/123"), "");
});

test("isMatchedBilibiliCollectionEntry matches BV, AV, ep, ss and page params", () => {
  assert.equal(
    isMatchedBilibiliCollectionEntry(
      "https://www.bilibili.com/video/BV1xx411c7mD?p=2",
      "https://www.bilibili.com/video/bv1xx411c7md?p=2"
    ),
    true
  );
  assert.equal(
    isMatchedBilibiliCollectionEntry(
      "https://www.bilibili.com/video/BV1xx411c7mD?p=2",
      "https://www.bilibili.com/video/BV1xx411c7mD?p=3"
    ),
    false
  );
  assert.equal(
    isMatchedBilibiliCollectionEntry(
      "https://www.bilibili.com/video/BV1xx411c7mD",
      "https://www.bilibili.com/video/BV1xx411c7mD?p=1"
    ),
    false
  );
  assert.equal(
    isMatchedBilibiliCollectionEntry(
      "https://www.bilibili.com/bangumi/play/ep123456",
      "https://www.bilibili.com/bangumi/play/EP123456"
    ),
    true
  );
  assert.equal(
    isMatchedBilibiliCollectionEntry(
      "https://www.bilibili.com/cheese/play/ss9988",
      "https://www.bilibili.com/cheese/play/ss9988"
    ),
    true
  );
  assert.equal(
    isMatchedBilibiliCollectionEntry(
      "https://www.youtube.com/watch?v=abc",
      "https://www.bilibili.com/video/BV1xx411c7mD"
    ),
    false
  );
});

test("Bilibili URL classifiers distinguish video, bangumi, space, pugv, favorite", () => {
  assert.equal(isBilibiliSourceUrl("https://b23.tv/xyz"), true);
  assert.equal(isBilibiliSourceUrl("https://m.bilibili.com/video/BV1xx"), true);
  assert.equal(isBilibiliSourceUrl("https://www.youtube.com/watch?v=1"), false);
  assert.equal(isBilibiliSourceUrl("https://evil.com/?q=bilibili.com"), false);
  assert.equal(isBilibiliSourceUrl("https://notbilibili.com/video/BV1xx"), false);

  assert.equal(isBilibiliBangumiSourceUrl("https://www.bilibili.com/bangumi/play/ep123"), true);
  assert.equal(isBilibiliBangumiSourceUrl("https://www.bilibili.com/cheese/play/ss456"), true);
  assert.equal(isBilibiliBangumiSourceUrl("https://www.bilibili.com/video/BV1xx"), false);

  assert.equal(isBilibiliSpaceSourceUrl("https://space.bilibili.com/12345"), true);
  assert.equal(isBilibiliSpaceSourceUrl("https://space.bilibili.com/12345/pugv"), false);
  assert.equal(isBilibiliSpaceSourceUrl("https://space.bilibili.com/12345/bangumi"), false);

  assert.equal(isBilibiliPugvSpaceSourceUrl("https://space.bilibili.com/12345/pugv"), true);
  assert.equal(isBilibiliBangumiSpaceSourceUrl("https://space.bilibili.com/12345/bangumi"), true);

  assert.equal(
    resolveBilibiliSpaceDirectParseScope("https://space.bilibili.com/12345/lists"),
    "lists"
  );
  assert.equal(
    resolveBilibiliSpaceDirectParseScope("https://space.bilibili.com/12345/video"),
    "videos"
  );
  assert.equal(
    resolveBilibiliSpaceDirectParseScope("https://space.bilibili.com/12345/upload/video"),
    "videos"
  );
  assert.equal(
    resolveBilibiliSpaceDirectParseScope("https://space.bilibili.com/12345/lists/999"),
    null
  );

  assert.equal(
    isBilibiliFavoriteSourceUrl("https://space.bilibili.com/12345/favlist"),
    true
  );
  assert.equal(
    isBilibiliFavoriteRootSourceUrl("https://space.bilibili.com/12345/favlist"),
    true
  );
  assert.equal(
    isBilibiliFavoriteRootSourceUrl("https://space.bilibili.com/12345/favlist?fid=67890"),
    false
  );
  assert.equal(
    isBilibiliFavoriteSourceUrl("https://www.bilibili.com/list/ml123456"),
    true
  );
});

test("YouTube URL classifiers and direct channel parse scope work across URL forms", () => {
  assert.equal(isYoutubeSourceUrl("https://youtu.be/abc"), true);
  assert.equal(isYoutubeSourceUrl("https://music.youtube.com/watch?v=abc"), true);
  assert.equal(isYoutubeSourceUrl("https://evil.com/?next=youtube.com"), false);
  assert.equal(isYoutubeSourceUrl("https://notyoutube.com/watch?v=abc"), false);
  assert.equal(isYoutubePlaylistSourceUrl("https://www.youtube.com/playlist?list=PL123"), true);
  assert.equal(isYoutubePlaylistSourceUrl("https://www.youtube.com/watch?v=abc&list=PL123"), true);
  assert.equal(isYoutubePlaylistSourceUrl("https://www.youtube.com/@OpenAI/videos"), false);

  assert.equal(isYoutubeChannelSourceUrl("https://www.youtube.com/@OpenAI"), true);
  assert.equal(isYoutubeChannelSourceUrl("https://www.youtube.com/channel/UC123"), true);
  assert.equal(isYoutubeChannelSourceUrl("https://www.youtube.com/c/Google"), true);
  assert.equal(isYoutubeChannelSourceUrl("https://www.youtube.com/user/Google"), true);
  assert.equal(isYoutubeChannelSourceUrl("https://www.youtube.com/watch?v=abc"), false);

  assert.equal(isLikelyYoutubeCollectionUrl("https://www.youtube.com/watch?v=abc&list=PL1"), true);
  assert.equal(isLikelyYoutubeCollectionUrl("https://www.youtube.com/watch?v=abc"), false);

  assert.equal(
    resolveYoutubeChannelDirectParseScope("https://www.youtube.com/@OpenAI/videos"),
    "videos"
  );
  assert.equal(
    resolveYoutubeChannelDirectParseScope("https://www.youtube.com/channel/UC123/shorts"),
    "shorts"
  );
  assert.equal(
    resolveYoutubeChannelDirectParseScope("https://www.youtube.com/c/Test/playlists"),
    "playlists"
  );
  assert.equal(
    resolveYoutubeChannelDirectParseScope("https://www.youtube.com/@OpenAI"),
    null
  );
});

test("clipboardHistory records, deduplicates, filters, removes, and suppresses internal copy", () => {
  clearAllClipboardHistory();
  assert.deepEqual(listClipboardHistory(), []);

  assert.equal(shouldRecordClipboardHistory("https://www.bilibili.com/video/BV1", "bilibili"), true);
  assert.equal(shouldRecordClipboardHistory("https://www.youtube.com/watch?v=1", "bilibili"), false);
  assert.equal(shouldRecordClipboardHistory("https://youtu.be/1", "youtube"), true);
  assert.equal(shouldRecordClipboardHistory("https://example.com", "all"), true);
  assert.equal(shouldRecordClipboardHistory("https://example.com", "none"), false);
  assert.equal(shouldRecordClipboardHistory("   ", "all"), false);

  recordClipboardHistory("https://www.bilibili.com/video/BV1");
  recordClipboardHistory("https://www.youtube.com/watch?v=1");
  recordClipboardHistory("https://www.bilibili.com/video/BV1");
  assert.deepEqual(
    listClipboardHistory().map((item) => item.text),
    ["https://www.bilibili.com/video/BV1", "https://www.youtube.com/watch?v=1"]
  );

  removeClipboardHistory("https://www.bilibili.com/video/BV1");
  assert.deepEqual(
    listClipboardHistory().map((item) => item.text),
    ["https://www.youtube.com/watch?v=1"]
  );

  markInternalClipboardCopy("  https://b23.tv/internal  ");
  assert.equal(consumeInternalClipboardCopy("https://b23.tv/other"), false);
  assert.equal(consumeInternalClipboardCopy("https://b23.tv/internal"), true);
  assert.equal(consumeInternalClipboardCopy("https://b23.tv/internal"), false);

  clearAllClipboardHistory();
  assert.equal(listClipboardHistory().length, 0);
});
