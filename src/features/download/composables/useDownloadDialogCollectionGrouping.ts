import { computed, ref, watch, type ComputedRef } from "vue";
import type { CollectionGroupIconKind } from "../components/CollectionGroupIcon.vue";
import {
  type BilibiliFavoriteFolderGroup,
  type CollectionEntryGroup,
  type CollectionEntryParentGroup,
  collectionEntrySelectionKey,
  isFavoriteCollectionEntry,
  normalizedCollectionTitle,
  normalizedFavoriteFolderTitle
} from "../components/downloadDialogHelpers";
import type { VideoPreview, VideoPreviewEntry } from "../../downloader/types";

export interface UseDownloadDialogCollectionGroupingOptions {
  collectionEntries: () => VideoPreviewEntry[];
  selectedCollectionUrls: () => string[];
  downloadCollection: () => boolean;
  parsingCollection: () => boolean;
  collectionParseError: () => string;
  collectionTotalCount: () => number;
  collectionParsedCount: () => number;
  videoPreview: () => VideoPreview | null;
  useGroupedCollectionPreview: ComputedRef<boolean>;
  isYoutubeSource: ComputedRef<boolean>;
  isYoutubeChannelSource: ComputedRef<boolean>;
  isBilibiliSpaceSource: ComputedRef<boolean>;
  isBilibiliFavoriteSource: ComputedRef<boolean>;
  isBilibiliFavoriteRootSource: ComputedRef<boolean>;
  isBilibiliBangumiSpaceSource: ComputedRef<boolean>;
  isBilibiliPugvSpaceSource: ComputedRef<boolean>;
  onCollectionEntryChange: (event: Event, url: string) => void;
  onCollectionEntriesChange?: (checked: boolean, entryKeys: string[]) => void;
}

export function formatCollectionProgressSummary(params: {
  parsingCollection: boolean;
  parsedCount: number;
  totalCount: number;
  entriesCount: number;
  isBilibiliBangumiSpace: boolean;
}): string {
  const parsed = Math.max(0, Math.floor(params.parsedCount));
  const total = Math.max(0, Math.floor(params.totalCount));
  const entriesCount = Math.max(0, Math.floor(params.entriesCount));

  if (params.isBilibiliBangumiSpace) {
    if (params.parsingCollection) {
      if (total > 0) {
        return `正在加载合集列表：已获取 ${parsed}/${total} 部 · 共 ${entriesCount} 集…`;
      }
      if (parsed > 0 || entriesCount > 0) {
        return `正在加载合集列表：已获取 ${parsed} 部 · 共 ${entriesCount} 集…`;
      }
      return "正在获取合集视频列表…";
    }
    return `已解析 ${parsed}/${total || parsed} 部 · 共 ${entriesCount} 集`;
  }

  const effectiveParsed = Math.max(parsed, entriesCount);
  if (params.parsingCollection) {
    if (total > 0 && total >= effectiveParsed) {
      return `正在加载合集列表：已获取 ${effectiveParsed}/${total} 个视频…`;
    }
    if (effectiveParsed > 0) {
      return `正在加载合集列表：已获取 ${effectiveParsed} 个视频…`;
    }
    return "正在获取合集视频列表…";
  }

  const resolvedTotal = total || effectiveParsed;
  return `已解析 ${effectiveParsed}/${resolvedTotal} 个视频`;
}

/**
 * 管理下载弹窗内 B站空间/收藏夹/番剧/课堂 与 YouTube 频道合集的多级分组、展开与勾选状态。
 */
export function useDownloadDialogCollectionGrouping(
  options: UseDownloadDialogCollectionGroupingOptions
) {
  const expandedCollectionGroups = ref<Record<string, boolean>>({});
  const hasCollectionEntries = computed(() => options.collectionEntries().length > 0);

  function resolveCollectionGroupIconKind(title: string): CollectionGroupIconKind {
    const normalized = title.trim();
    if (normalized === "Shorts") {
      return "shorts";
    }
    if (options.isYoutubeSource.value) {
      if (normalized === "普通视频") {
        return "yt-video";
      }
      return "yt-playlist";
    }
    if (normalized === "投稿视频" || normalized === "普通视频") {
      return "video";
    }
    if (
      options.isBilibiliBangumiSpaceSource.value
      || normalized.includes("追番")
      || normalized.includes("追剧")
    ) {
      return "bangumi";
    }
    if (
      options.isBilibiliPugvSpaceSource.value
      || normalized.includes("课堂")
      || normalized.includes("章节")
    ) {
      return "course";
    }
    if (
      normalized.includes("收藏夹")
      || normalized.includes("TA创建的")
      || normalized.includes("TA追的")
    ) {
      return "favorite";
    }
    return "collection";
  }

  function shouldFlattenFavoriteFolderNormalGroup(group: BilibiliFavoriteFolderGroup) {
    return options.isBilibiliBangumiSpaceSource.value
      && Boolean(group.normalGroup)
      && !group.allCollectionsGroup
      && !group.allSeriesGroup;
  }

  function shouldFlattenFavoriteFolderCollectionGroups(group: BilibiliFavoriteFolderGroup) {
    return (
      (options.isBilibiliBangumiSpaceSource.value && Boolean(group.allCollectionsGroup))
      || (
        options.isBilibiliFavoriteRootSource.value
        && Boolean(group.allCollectionsGroup)
        && !group.normalGroup
        && !group.allSeriesGroup
        && (
          group.allCollectionsGroup?.title === group.title
          || group.title === "TA追的合集/收藏夹"
          || group.title === "TA创建的收藏夹"
        )
      )
    );
  }

  function resolveCollectionGroupIdentity(entry: VideoPreviewEntry) {
    const kind = entry.collectionKind?.trim() || "";
    const title = normalizedCollectionTitle(entry);

    if (!kind && !title) {
      return null;
    }

    if (kind === "series") {
      const resolvedTitle = title || "未命名系列";
      return {
        key: `series:${resolvedTitle}`,
        title: `系列·${resolvedTitle}`
      };
    }

    if (kind === "course_section") {
      const resolvedTitle = title || "未命名章节";
      return {
        key: `course-section:${resolvedTitle}`,
        title: resolvedTitle
      };
    }

    if (kind === "favorite_folder") {
      const resolvedTitle = title || "未命名收藏夹";
      return {
        key: `favorite-folder:${resolvedTitle}`,
        title: `收藏夹·${resolvedTitle}`
      };
    }

    const resolvedTitle = title || "未命名合集";
    return {
      key: `collection:${resolvedTitle}`,
      title: options.isYoutubeChannelSource.value
        ? (resolvedTitle === "Shorts" ? "Shorts" : `播放列表·${resolvedTitle}`)
        : resolvedTitle
    };
  }

  const groupedCollectionEntries = computed<CollectionEntryGroup[]>(() => {
    if (!options.useGroupedCollectionPreview.value) {
      return [];
    }

    const normalEntries: VideoPreviewEntry[] = [];
    const collectionGroups = new Map<string, CollectionEntryGroup>();

    for (const entry of options.collectionEntries()) {
      const groupIdentity = resolveCollectionGroupIdentity(entry);
      if (!groupIdentity) {
        normalEntries.push(entry);
        continue;
      }

      const existingGroup = collectionGroups.get(groupIdentity.key);
      if (existingGroup) {
        existingGroup.entries.push(entry);
        continue;
      }

      collectionGroups.set(groupIdentity.key, {
        key: groupIdentity.key,
        title: groupIdentity.title,
        entries: [entry]
      });
    }

    const groups: CollectionEntryGroup[] = [];
    if (normalEntries.length > 0) {
      groups.push({
        key: "normal",
        title: options.isYoutubeSource.value ? "普通视频" : "投稿视频",
        entries: normalEntries
      });
    }

    groups.push(...collectionGroups.values());
    return groups;
  });

  const bilibiliSpaceGroupedCollections = computed(() => {
    if (!options.isBilibiliSpaceSource.value || options.isBilibiliFavoriteSource.value) {
      return { normalGroup: null, allCollectionsGroup: null, allSeriesGroup: null };
    }
    const normalEntries: VideoPreviewEntry[] = [];
    const collectionGroups = new Map<string, CollectionEntryGroup>();
    const seriesGroups = new Map<string, CollectionEntryGroup>();

    for (const entry of options.collectionEntries()) {
      const normalizedTitle = normalizedCollectionTitle(entry);
      const isSeries = entry.collectionKind?.trim() === "series";
      const isCollection = Boolean(normalizedTitle) && !isSeries;

      if (!normalizedTitle && !isSeries) {
        normalEntries.push(entry);
        continue;
      }

      const groupKey = isSeries
        ? `series:${normalizedTitle || "未命名系列"}`
        : `collection:${normalizedTitle || "未命名合集"}`;
      const groupTitle = isSeries
        ? `系列·${normalizedTitle || "未命名系列"}`
        : (normalizedTitle || "未命名合集");
      const targetGroups = isCollection ? collectionGroups : seriesGroups;
      const existingGroup = targetGroups.get(groupKey);

      if (existingGroup) {
        existingGroup.entries.push(entry);
        continue;
      }

      targetGroups.set(groupKey, {
        key: groupKey,
        title: groupTitle,
        entries: [entry]
      });
    }

    return {
      normalGroup: normalEntries.length > 0
        ? {
          key: "normal",
          title: "投稿视频",
          entries: normalEntries
        }
        : null,
      allCollectionsGroup: collectionGroups.size > 0
        ? {
          key: "all-collections",
          title: "全部集合",
          groups: [...collectionGroups.values()]
        }
        : null,
      allSeriesGroup: seriesGroups.size > 0
        ? {
          key: "all-series",
          title: "全部系列",
          groups: [...seriesGroups.values()]
        }
        : null
    };
  });

  const bilibiliFavoriteGroupedCollections = computed<BilibiliFavoriteFolderGroup[]>(() => {
    if (
      !options.isBilibiliFavoriteSource.value
      && !options.isBilibiliPugvSpaceSource.value
      && !options.isBilibiliBangumiSpaceSource.value
    ) {
      return [];
    }
    const folderGroups = new Map<string, {
      key: string;
      title: string;
      normalEntries: VideoPreviewEntry[];
      collectionGroups: Map<string, CollectionEntryGroup>;
      seriesGroups: Map<string, CollectionEntryGroup>;
    }>();

    for (const entry of options.collectionEntries()) {
      const folderTitle = normalizedFavoriteFolderTitle(entry);
      if (!folderTitle) {
        continue;
      }

      let folderGroup = folderGroups.get(folderTitle);
      if (!folderGroup) {
        folderGroup = {
          key: `favorite-folder:${folderTitle}`,
          title: folderTitle,
          normalEntries: [],
          collectionGroups: new Map<string, CollectionEntryGroup>(),
          seriesGroups: new Map<string, CollectionEntryGroup>()
        };
        folderGroups.set(folderTitle, folderGroup);
      }

      if (!isFavoriteCollectionEntry(entry)) {
        folderGroup.normalEntries.push(entry);
        continue;
      }

      const normalizedTitle = normalizedCollectionTitle(entry);
      const isSeries = entry.collectionKind?.trim() === "series";
      const targetGroups = isSeries ? folderGroup.seriesGroups : folderGroup.collectionGroups;
      const subgroupKey = isSeries
        ? `favorite-folder-series:${folderTitle}:${normalizedTitle || "未命名系列"}`
        : `favorite-folder-collection:${folderTitle}:${normalizedTitle || "未命名合集"}`;
      const subgroupTitle = isSeries
        ? `系列·${normalizedTitle || "未命名系列"}`
        : entry.collectionKind?.trim() === "favorite_folder"
          ? `收藏夹·${normalizedTitle || "未命名收藏夹"}`
        : options.isBilibiliBangumiSpaceSource.value
          ? normalizedTitle || "未命名番剧/影视"
        : options.isBilibiliPugvSpaceSource.value
          ? `章节·${normalizedTitle || "未命名章节"}`
          : (normalizedTitle || "未命名合集");
      const existingSubgroup = targetGroups.get(subgroupKey);
      if (existingSubgroup) {
        existingSubgroup.entries.push(entry);
        continue;
      }

      targetGroups.set(subgroupKey, {
        key: subgroupKey,
        title: subgroupTitle,
        entries: [entry]
      });
    }

    return [...folderGroups.values()].map((group) => ({
      key: group.key,
      title: group.title,
      normalGroup: group.normalEntries.length > 0
        ? {
          key: `${group.key}:normal`,
          title: "投稿视频",
          entries: group.normalEntries
        }
        : null,
      allCollectionsGroup: group.collectionGroups.size > 0
        ? {
          key: `${group.key}:all-collections`,
          title: options.isBilibiliPugvSpaceSource.value ? "全部章节" : "全部合集",
          groups: [...group.collectionGroups.values()]
        }
        : null,
      allSeriesGroup: group.seriesGroups.size > 0
        ? {
          key: `${group.key}:all-series`,
          title: "全部系列",
          groups: [...group.seriesGroups.values()]
        }
        : null
    }));
  });

  const youtubeChannelGroupedCollections = computed(() => {
    if (!options.isYoutubeChannelSource.value) {
      return { normalGroups: [], allPlaylistsGroup: null };
    }
    const normalGroups = new Map<string, CollectionEntryGroup>();
    const playlistGroups = new Map<string, CollectionEntryGroup>();

    for (const entry of options.collectionEntries()) {
      const normalizedTitle = normalizedCollectionTitle(entry);
      const isPlaylist = Boolean(normalizedTitle) && normalizedTitle !== "Shorts";
      const groupKey = normalizedTitle
        ? (isPlaylist ? `playlist:${normalizedTitle}` : `shorts:${normalizedTitle}`)
        : "normal";
      const groupTitle = !normalizedTitle
        ? "普通视频"
        : normalizedTitle === "Shorts"
          ? "Shorts"
          : `播放列表·${normalizedTitle}`;
      const targetGroups = isPlaylist ? playlistGroups : normalGroups;
      const existingGroup = targetGroups.get(groupKey);

      if (existingGroup) {
        existingGroup.entries.push(entry);
        continue;
      }

      targetGroups.set(groupKey, {
        key: groupKey,
        title: groupTitle,
        entries: [entry]
      });
    }

    const orderedNormalGroups = [...normalGroups.values()].sort((left, right) => {
      if (left.key === "normal" && right.key !== "normal") return -1;
      if (right.key === "normal" && left.key !== "normal") return 1;
      return 0;
    });

    return {
      normalGroups: orderedNormalGroups,
      allPlaylistsGroup: playlistGroups.size > 0
        ? {
          key: "all-playlists",
          title: "全部播放列表",
          groups: [...playlistGroups.values()]
        }
        : null
    };
  });

  const showGroupedCollectionEntries = computed(() => (
    options.useGroupedCollectionPreview.value && groupedCollectionEntries.value.length > 0
  ));

  const showBilibiliSpaceGroupedCollections = computed(() => (
    options.isBilibiliSpaceSource.value
    && !options.isBilibiliFavoriteSource.value
    && (
      Boolean(bilibiliSpaceGroupedCollections.value.normalGroup)
      || Boolean(bilibiliSpaceGroupedCollections.value.allCollectionsGroup)
      || Boolean(bilibiliSpaceGroupedCollections.value.allSeriesGroup)
    )
  ));

  const showBilibiliFavoriteGroupedCollections = computed(() => (
    (
      options.isBilibiliFavoriteSource.value
      || options.isBilibiliPugvSpaceSource.value
      || options.isBilibiliBangumiSpaceSource.value
    )
    && bilibiliFavoriteGroupedCollections.value.length > 0
  ));

  const showYoutubeChannelGroupedCollections = computed(() => (
    options.isYoutubeChannelSource.value && (
      youtubeChannelGroupedCollections.value.normalGroups.length > 0
      || Boolean(youtubeChannelGroupedCollections.value.allPlaylistsGroup)
    )
  ));

  const expandableCollectionKeys = computed(() => {
    if (showBilibiliSpaceGroupedCollections.value) {
      return [
        ...(bilibiliSpaceGroupedCollections.value.normalGroup ? [bilibiliSpaceGroupedCollections.value.normalGroup.key] : []),
        ...(bilibiliSpaceGroupedCollections.value.allCollectionsGroup
          ? [
            bilibiliSpaceGroupedCollections.value.allCollectionsGroup.key,
            ...bilibiliSpaceGroupedCollections.value.allCollectionsGroup.groups.map((group) => group.key)
          ]
          : []),
        ...(bilibiliSpaceGroupedCollections.value.allSeriesGroup
          ? [
            bilibiliSpaceGroupedCollections.value.allSeriesGroup.key,
            ...bilibiliSpaceGroupedCollections.value.allSeriesGroup.groups.map((group) => group.key)
          ]
          : [])
      ];
    }

    if (showBilibiliFavoriteGroupedCollections.value) {
      return bilibiliFavoriteGroupedCollections.value.flatMap((group) => [
        group.key,
        ...(group.normalGroup ? [group.normalGroup.key] : []),
        ...(group.allCollectionsGroup
          ? [
            group.allCollectionsGroup.key,
            ...group.allCollectionsGroup.groups.map((item) => item.key)
          ]
          : []),
        ...(group.allSeriesGroup
          ? [
            group.allSeriesGroup.key,
            ...group.allSeriesGroup.groups.map((item) => item.key)
          ]
          : [])
      ]);
    }

    if (showYoutubeChannelGroupedCollections.value) {
      return [
        ...youtubeChannelGroupedCollections.value.normalGroups.map((group) => group.key),
        ...(youtubeChannelGroupedCollections.value.allPlaylistsGroup
          ? [
            youtubeChannelGroupedCollections.value.allPlaylistsGroup.key,
            ...youtubeChannelGroupedCollections.value.allPlaylistsGroup.groups.map((group) => group.key)
          ]
          : [])
      ];
    }

    return groupedCollectionEntries.value.map((group) => group.key);
  });

  watch(expandableCollectionKeys, (keys) => {
    const nextExpandedState: Record<string, boolean> = {};
    for (const key of keys) {
      nextExpandedState[key] = expandedCollectionGroups.value[key] ?? false;
    }
    expandedCollectionGroups.value = nextExpandedState;
  }, { immediate: true });

  const showCollectionSection = computed(() => (
    options.downloadCollection()
    || options.parsingCollection()
    || Boolean(options.collectionParseError())
    || hasCollectionEntries.value
  ));

  const collectionResolvedTotal = computed(() => (
    options.collectionTotalCount()
    || options.videoPreview()?.entryCount
    || options.collectionEntries().length
  ));

  const selectedCollectionCount = computed(() => options.selectedCollectionUrls().length);

  const collectionParsingIncomplete = computed(() => (
    options.parsingCollection()
    || options.collectionParsedCount() < collectionResolvedTotal.value
  ));

  const collectionProgressSummary = computed(() => formatCollectionProgressSummary({
    parsingCollection: options.parsingCollection(),
    parsedCount: options.collectionParsedCount(),
    totalCount: options.collectionTotalCount() || options.videoPreview()?.entryCount || 0,
    entriesCount: options.collectionEntries().length,
    isBilibiliBangumiSpace: options.isBilibiliBangumiSpaceSource.value
  }));

  const collectionSectionTitle = computed(() => (
    collectionParsingIncomplete.value
      ? collectionProgressSummary.value
      : `已选择 ${selectedCollectionCount.value}/${options.collectionEntries().length || collectionResolvedTotal.value}`
  ));

  function toggleCollectionGroup(key: string) {
    expandedCollectionGroups.value = {
      ...expandedCollectionGroups.value,
      [key]: !expandedCollectionGroups.value[key]
    };
  }

  const selectedCollectionUrlSet = computed(() => new Set(options.selectedCollectionUrls()));

  function isCollectionGroupSelected(group: CollectionEntryGroup) {
    const selectedSet = selectedCollectionUrlSet.value;
    return group.entries.length > 0
      && group.entries.every((entry) => selectedSet.has(collectionEntrySelectionKey(entry)));
  }

  function isCollectionParentGroupSelected(group: CollectionEntryParentGroup) {
    return group.groups.length > 0 && group.groups.every((item) => isCollectionGroupSelected(item));
  }

  function selectedCollectionGroupCount(group: CollectionEntryGroup) {
    const selectedSet = selectedCollectionUrlSet.value;
    return group.entries.filter((entry) => selectedSet.has(collectionEntrySelectionKey(entry))).length;
  }

  function selectedCollectionParentGroupCount(group: CollectionEntryParentGroup | null) {
    if (!group) {
      return 0;
    }
    return group.groups.filter((item) => isCollectionGroupSelected(item)).length;
  }

  function applyBatchEntrySelection(entryKeys: string[], checked: boolean) {
    if (!entryKeys.length) {
      return;
    }
    if (options.onCollectionEntriesChange) {
      options.onCollectionEntriesChange(checked, entryKeys);
      return;
    }
    for (const entryKey of entryKeys) {
      options.onCollectionEntryChange(
        { target: { checked } } as unknown as Event,
        entryKey
      );
    }
  }

  function handleCollectionGroupSelectAll(group: CollectionEntryGroup, checked: boolean) {
    const entryKeys = group.entries.map((entry) => collectionEntrySelectionKey(entry));
    applyBatchEntrySelection(entryKeys, checked);
  }

  function handleCollectionParentGroupSelectAll(group: CollectionEntryParentGroup, checked: boolean) {
    const entryKeys = group.groups.flatMap((childGroup) => (
      childGroup.entries.map((entry) => collectionEntrySelectionKey(entry))
    ));
    applyBatchEntrySelection(entryKeys, checked);
  }

  function isFavoriteFolderSelected(group: BilibiliFavoriteFolderGroup) {
    const normalSelected = group.normalGroup ? isCollectionGroupSelected(group.normalGroup) : true;
    const collectionsSelected = group.allCollectionsGroup
      ? isCollectionParentGroupSelected(group.allCollectionsGroup)
      : true;
    const seriesSelected = group.allSeriesGroup
      ? isCollectionParentGroupSelected(group.allSeriesGroup)
      : true;
    const hasAnyChildren = Boolean(group.normalGroup || group.allCollectionsGroup || group.allSeriesGroup);
    return hasAnyChildren && normalSelected && collectionsSelected && seriesSelected;
  }

  function handleFavoriteFolderSelectAll(group: BilibiliFavoriteFolderGroup, checked: boolean) {
    const entryKeys: string[] = [];
    if (group.normalGroup) {
      entryKeys.push(...group.normalGroup.entries.map((entry) => collectionEntrySelectionKey(entry)));
    }
    if (group.allCollectionsGroup) {
      entryKeys.push(
        ...group.allCollectionsGroup.groups.flatMap((childGroup) => (
          childGroup.entries.map((entry) => collectionEntrySelectionKey(entry))
        ))
      );
    }
    if (group.allSeriesGroup) {
      entryKeys.push(
        ...group.allSeriesGroup.groups.flatMap((childGroup) => (
          childGroup.entries.map((entry) => collectionEntrySelectionKey(entry))
        ))
      );
    }
    applyBatchEntrySelection(entryKeys, checked);
  }

  return {
    expandedCollectionGroups,
    hasCollectionEntries,
    resolveCollectionGroupIconKind,
    shouldFlattenFavoriteFolderNormalGroup,
    shouldFlattenFavoriteFolderCollectionGroups,
    groupedCollectionEntries,
    bilibiliSpaceGroupedCollections,
    bilibiliFavoriteGroupedCollections,
    youtubeChannelGroupedCollections,
    showGroupedCollectionEntries,
    showBilibiliSpaceGroupedCollections,
    showBilibiliFavoriteGroupedCollections,
    showYoutubeChannelGroupedCollections,
    showCollectionSection,
    collectionResolvedTotal,
    selectedCollectionCount,
    collectionParsingIncomplete,
    collectionProgressSummary,
    collectionSectionTitle,
    selectedCollectionUrlSet,
    toggleCollectionGroup,
    isCollectionGroupSelected,
    isCollectionParentGroupSelected,
    selectedCollectionGroupCount,
    selectedCollectionParentGroupCount,
    handleCollectionGroupSelectAll,
    handleCollectionParentGroupSelectAll,
    isFavoriteFolderSelected,
    handleFavoriteFolderSelectAll
  };
}
