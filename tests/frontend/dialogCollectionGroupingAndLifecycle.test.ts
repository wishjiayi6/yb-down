import test from "node:test";
import assert from "node:assert/strict";
import { computed, effectScope, ref } from "vue";
import {
  formatCollectionProgressSummary,
  useDownloadDialogCollectionGrouping
} from "../../src/features/download/composables/useDownloadDialogCollectionGrouping";
import { collectionEntrySelectionKey } from "../../src/features/download/components/downloadDialogHelpers";
import type { VideoPreview, VideoPreviewEntry } from "../../src/features/downloader/types";

function makeEntry(overrides: Partial<VideoPreviewEntry> = {}): VideoPreviewEntry {
  return {
    title: "测试视频",
    url: "https://www.bilibili.com/video/BV1xx411c7mD",
    ...overrides
  };
}

test("formatCollectionProgressSummary: covers Bilibili bangumi space and standard video collections", () => {
  // Bangumi space parsing states
  assert.equal(
    formatCollectionProgressSummary({
      parsingCollection: true,
      parsedCount: 3,
      totalCount: 10,
      entriesCount: 36,
      isBilibiliBangumiSpace: true
    }),
    "正在加载合集列表：已获取 3/10 部 · 共 36 集…"
  );
  assert.equal(
    formatCollectionProgressSummary({
      parsingCollection: true,
      parsedCount: 2,
      totalCount: 0,
      entriesCount: 24,
      isBilibiliBangumiSpace: true
    }),
    "正在加载合集列表：已获取 2 部 · 共 24 集…"
  );
  assert.equal(
    formatCollectionProgressSummary({
      parsingCollection: true,
      parsedCount: 0,
      totalCount: 0,
      entriesCount: 0,
      isBilibiliBangumiSpace: true
    }),
    "正在获取合集视频列表…"
  );
  assert.equal(
    formatCollectionProgressSummary({
      parsingCollection: false,
      parsedCount: 5,
      totalCount: 5,
      entriesCount: 60,
      isBilibiliBangumiSpace: true
    }),
    "已解析 5/5 部 · 共 60 集"
  );

  // Regular video collection parsing states
  assert.equal(
    formatCollectionProgressSummary({
      parsingCollection: true,
      parsedCount: 4,
      totalCount: 20,
      entriesCount: 6,
      isBilibiliBangumiSpace: false
    }),
    "正在加载合集列表：已获取 6/20 个视频…"
  );
  assert.equal(
    formatCollectionProgressSummary({
      parsingCollection: true,
      parsedCount: 0,
      totalCount: 0,
      entriesCount: 3,
      isBilibiliBangumiSpace: false
    }),
    "正在加载合集列表：已获取 3 个视频…"
  );
  assert.equal(
    formatCollectionProgressSummary({
      parsingCollection: false,
      parsedCount: 8,
      totalCount: 10,
      entriesCount: 10,
      isBilibiliBangumiSpace: false
    }),
    "已解析 10/10 个视频"
  );
});

test("useDownloadDialogCollectionGrouping: Bilibili space grouping, expand toggle, and batch selection", () => {
  const entries = ref<VideoPreviewEntry[]>([
    makeEntry({ title: "普通投稿 1", url: "https://www.bilibili.com/video/BV1000000001" }),
    makeEntry({
      title: "合集视频 A",
      url: "https://www.bilibili.com/video/BV1000000002",
      collectionTitle: "Rust 教程"
    }),
    makeEntry({
      title: "合集视频 B",
      url: "https://www.bilibili.com/video/BV1000000003",
      collectionTitle: "Rust 教程"
    }),
    makeEntry({
      title: "系列视频 1",
      url: "https://www.bilibili.com/video/BV1000000004",
      collectionKind: "series",
      collectionTitle: "系统编程"
    })
  ]);
  const selectedUrls = ref<string[]>([
    collectionEntrySelectionKey(entries.value[1])
  ]);
  const batchCalls: Array<{ checked: boolean; keys: string[] }> = [];

  const scope = effectScope();
  const grouping = scope.run(() =>
    useDownloadDialogCollectionGrouping({
      collectionEntries: () => entries.value,
      selectedCollectionUrls: () => selectedUrls.value,
      downloadCollection: () => true,
      parsingCollection: () => false,
      collectionParseError: () => "",
      collectionTotalCount: () => 4,
      collectionParsedCount: () => 4,
      videoPreview: () => ({ title: "UP主空间", entryCount: 4 } as VideoPreview),
      useGroupedCollectionPreview: computed(() => true),
      isYoutubeSource: computed(() => false),
      isYoutubeChannelSource: computed(() => false),
      isBilibiliSpaceSource: computed(() => true),
      isBilibiliFavoriteSource: computed(() => false),
      isBilibiliFavoriteRootSource: computed(() => false),
      isBilibiliBangumiSpaceSource: computed(() => false),
      isBilibiliPugvSpaceSource: computed(() => false),
      onCollectionEntryChange: () => {},
      onCollectionEntriesChange: (checked, entryKeys) => {
        batchCalls.push({ checked, keys: entryKeys });
      }
    })
  )!;

  try {
    assert.equal(grouping.hasCollectionEntries.value, true);
    assert.equal(grouping.showBilibiliSpaceGroupedCollections.value, true);
    assert.equal(grouping.collectionSectionTitle.value, "已选择 1/4");

    const space = grouping.bilibiliSpaceGroupedCollections.value;
    assert.equal(space.normalGroup?.entries.length, 1);
    assert.equal(space.allCollectionsGroup?.groups.length, 1);
    assert.equal(space.allCollectionsGroup?.groups[0].title, "Rust 教程");
    assert.equal(space.allCollectionsGroup?.groups[0].entries.length, 2);
    assert.equal(space.allSeriesGroup?.groups.length, 1);
    assert.equal(space.allSeriesGroup?.groups[0].title, "系列·系统编程");

    // Partial selection check
    const rustGroup = space.allCollectionsGroup!.groups[0];
    assert.equal(grouping.selectedCollectionGroupCount(rustGroup), 1);
    assert.equal(grouping.isCollectionGroupSelected(rustGroup), false);
    assert.equal(grouping.isCollectionParentGroupSelected(space.allCollectionsGroup!), false);

    // Toggle expand
    assert.equal(grouping.expandedCollectionGroups.value["normal"], false);
    grouping.toggleCollectionGroup("normal");
    assert.equal(grouping.expandedCollectionGroups.value["normal"], true);

    // Batch select group
    grouping.handleCollectionGroupSelectAll(rustGroup, true);
    assert.equal(batchCalls.length, 1);
    assert.equal(batchCalls[0].checked, true);
    assert.equal(batchCalls[0].keys.length, 2);

    // Select both entries -> group and parent group become selected
    selectedUrls.value = [
      collectionEntrySelectionKey(entries.value[1]),
      collectionEntrySelectionKey(entries.value[2])
    ];
    assert.equal(grouping.isCollectionGroupSelected(rustGroup), true);
    assert.equal(grouping.isCollectionParentGroupSelected(space.allCollectionsGroup!), true);
    assert.equal(grouping.selectedCollectionParentGroupCount(space.allCollectionsGroup), 1);

    // Icon resolution
    assert.equal(grouping.resolveCollectionGroupIconKind("Shorts"), "shorts");
    assert.equal(grouping.resolveCollectionGroupIconKind("投稿视频"), "video");
    assert.equal(grouping.resolveCollectionGroupIconKind("TA追番"), "bangumi");
    assert.equal(grouping.resolveCollectionGroupIconKind("课程章节"), "course");
    assert.equal(grouping.resolveCollectionGroupIconKind("默认收藏夹"), "favorite");
    assert.equal(grouping.resolveCollectionGroupIconKind("Rust 教程"), "collection");
  } finally {
    scope.stop();
  }
});

test("useDownloadDialogCollectionGrouping: Bilibili favorite folders and YouTube channel grouping", () => {
  const favEntries = ref<VideoPreviewEntry[]>([
    makeEntry({
      title: "收藏视频 1",
      url: "https://www.bilibili.com/video/BV1111111111",
      favoriteFolderTitle: "默认收藏夹"
    }),
    makeEntry({
      title: "收藏合集视频 1",
      url: "https://www.bilibili.com/video/BV1111111112",
      favoriteFolderTitle: "默认收藏夹",
      collectionTitle: "前端合集"
    })
  ]);
  const selectedFavUrls = ref<string[]>([
    collectionEntrySelectionKey(favEntries.value[0]),
    collectionEntrySelectionKey(favEntries.value[1])
  ]);
  const singleFallbackCalls: string[] = [];

  const favScope = effectScope();
  const favGrouping = favScope.run(() =>
    useDownloadDialogCollectionGrouping({
      collectionEntries: () => favEntries.value,
      selectedCollectionUrls: () => selectedFavUrls.value,
      downloadCollection: () => true,
      parsingCollection: () => false,
      collectionParseError: () => "",
      collectionTotalCount: () => 2,
      collectionParsedCount: () => 2,
      videoPreview: () => null,
      useGroupedCollectionPreview: computed(() => true),
      isYoutubeSource: computed(() => false),
      isYoutubeChannelSource: computed(() => false),
      isBilibiliSpaceSource: computed(() => false),
      isBilibiliFavoriteSource: computed(() => true),
      isBilibiliFavoriteRootSource: computed(() => true),
      isBilibiliBangumiSpaceSource: computed(() => false),
      isBilibiliPugvSpaceSource: computed(() => false),
      onCollectionEntryChange: (_ev, url) => {
        singleFallbackCalls.push(url);
      }
    })
  )!;

  try {
    const folders = favGrouping.bilibiliFavoriteGroupedCollections.value;
    assert.equal(folders.length, 1);
    assert.equal(folders[0].title, "默认收藏夹");
    assert.equal(favGrouping.isFavoriteFolderSelected(folders[0]), true);

    // Without onCollectionEntriesChange, falls back to per-entry onCollectionEntryChange
    favGrouping.handleFavoriteFolderSelectAll(folders[0], false);
    assert.equal(singleFallbackCalls.length, 2);
  } finally {
    favScope.stop();
  }

  // YouTube channel grouping
  const ytEntries = ref<VideoPreviewEntry[]>([
    makeEntry({ title: "YT Normal", url: "https://www.youtube.com/watch?v=aaaaaaaaaaa" }),
    makeEntry({
      title: "YT Short",
      url: "https://www.youtube.com/shorts/bbbbbbbbbbb",
      collectionTitle: "Shorts"
    }),
    makeEntry({
      title: "YT Playlist Item",
      url: "https://www.youtube.com/watch?v=ccccccccccc",
      collectionTitle: "Dev Logs"
    })
  ]);
  const ytScope = effectScope();
  const ytGrouping = ytScope.run(() =>
    useDownloadDialogCollectionGrouping({
      collectionEntries: () => ytEntries.value,
      selectedCollectionUrls: () => [],
      downloadCollection: () => true,
      parsingCollection: () => false,
      collectionParseError: () => "",
      collectionTotalCount: () => 3,
      collectionParsedCount: () => 3,
      videoPreview: () => null,
      useGroupedCollectionPreview: computed(() => true),
      isYoutubeSource: computed(() => true),
      isYoutubeChannelSource: computed(() => true),
      isBilibiliSpaceSource: computed(() => false),
      isBilibiliFavoriteSource: computed(() => false),
      isBilibiliFavoriteRootSource: computed(() => false),
      isBilibiliBangumiSpaceSource: computed(() => false),
      isBilibiliPugvSpaceSource: computed(() => false),
      onCollectionEntryChange: () => {}
    })
  )!;

  try {
    assert.equal(ytGrouping.resolveCollectionGroupIconKind("普通视频"), "yt-video");
    assert.equal(ytGrouping.resolveCollectionGroupIconKind("Shorts"), "shorts");
    assert.equal(ytGrouping.resolveCollectionGroupIconKind("播放列表·Dev Logs"), "yt-playlist");
    assert.equal(ytGrouping.showYoutubeChannelGroupedCollections.value, true);
    assert.ok(ytGrouping.youtubeChannelGroupedCollections.value.allPlaylistsGroup);
  } finally {
    ytScope.stop();
  }
});
