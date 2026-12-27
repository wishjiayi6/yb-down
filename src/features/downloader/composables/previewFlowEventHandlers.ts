import type { Ref } from "vue";
import type {
  CollectionDoneEvent,
  CollectionEntryEvent,
  CollectionErrorEvent,
  CollectionProgressEvent,
  DownloadDialogItem,
  ParseTaskItem,
  PreviewDoneEvent,
  PreviewErrorEvent,
  PreviewProgressEvent,
  VideoPreview,
  VideoPreviewEntry
} from "../types";
import {
  isBilibiliBangumiSourceUrl,
  isBilibiliBangumiSpaceSourceUrl,
  isBilibiliPugvSpaceSourceUrl,
  isBilibiliSpaceSourceUrl,
  isMatchedBilibiliCollectionEntry,
  isYoutubeChannelSourceUrl,
  isYoutubeSourceUrl
} from "../utils/sourceUrls";
import { dialogPreviewNeedsOptionRefresh } from "./previewFlowDialogState";
import {
  collectionEntrySelectionKey,
  mergeChannelPreviewProfile,
  shouldPreserveYoutubeChannelIdentity
} from "./previewFlowProfileHelpers";
import { createPendingPreview } from "./useDownloaderState";

export interface PreviewFlowEventHandlersContext {
  downloadDialogs: Ref<DownloadDialogItem[]>;
  actionMessage: Ref<string>;
  dialogPreviewRefreshVersions: Map<string, number>;
  appendLog: (line: string) => void;
  isPreviewSessionCancelled: (sessionId: string | null | undefined) => boolean;
  clearCancelledPreviewSession: (sessionId: string | null | undefined) => void;
  getDialogItem: (id: string) => DownloadDialogItem | null | undefined;
  getDialogByCollectionSessionId: (sessionId: string) => DownloadDialogItem | null | undefined;
  updateDialogItem: (id: string, updater: (item: DownloadDialogItem) => DownloadDialogItem) => void;
  syncDownloadDialog: (id: string) => void;
  syncDialogOptions: (item: DownloadDialogItem, preview: VideoPreview) => DownloadDialogItem;
  refreshDialogPreviewEstimateForUrl: (id: string, previewUrl: string, force?: boolean) => Promise<void>;
  revealCollectionDialogEarly: (id: string) => void;
  shouldShowParseTask: (url: string) => boolean;
  updateCollectionParseTask: (
    sessionId: string,
    builder: (dialog: DownloadDialogItem) => ParseTaskItem
  ) => DownloadDialogItem | null | undefined;
  upsertParseTask: (nextTask: ParseTaskItem) => void;
  removeLocalParsePlaceholderByUrl: (url: string, keepSessionId: string) => void;
  removeParseTask: (sessionId: string) => void;
  releaseActivePreviewUrl: (sessionId: string | null | undefined) => void;
  maybeOpenDialog: (id: string) => void;
  shouldOpenDetachedPreviewWindow: () => boolean;
  openDetachedDownloadDialog: (id: string) => Promise<void>;
  raiseYoutubeVerificationPrompt: (url: string, message: string) => void;
}

export function createPreviewFlowEventHandlers(ctx: PreviewFlowEventHandlersContext) {
  const {
    downloadDialogs,
    actionMessage,
    dialogPreviewRefreshVersions,
    appendLog,
    isPreviewSessionCancelled,
    clearCancelledPreviewSession,
    getDialogItem,
    getDialogByCollectionSessionId,
    updateDialogItem,
    syncDownloadDialog,
    syncDialogOptions,
    refreshDialogPreviewEstimateForUrl,
    revealCollectionDialogEarly,
    shouldShowParseTask,
    updateCollectionParseTask,
    upsertParseTask,
    removeLocalParsePlaceholderByUrl,
    removeParseTask,
    releaseActivePreviewUrl,
    maybeOpenDialog,
    shouldOpenDetachedPreviewWindow,
    openDetachedDownloadDialog,
    raiseYoutubeVerificationPrompt
  } = ctx;

  const COLLECTION_ENTRY_BATCH_DELAY_MS = 75;
  const pendingCollectionEntryBuffers = new Map<string, VideoPreviewEntry[]>();
  const pendingCollectionEntryTimers = new Map<string, number>();

  function clearPendingCollectionEntryBuffer(sessionId: string) {
    const timer = pendingCollectionEntryTimers.get(sessionId);
    if (timer !== undefined && typeof window !== "undefined") {
      window.clearTimeout(timer);
    }
    pendingCollectionEntryTimers.delete(sessionId);
    pendingCollectionEntryBuffers.delete(sessionId);
  }

  function clearAllPendingCollectionEntryBuffers() {
    if (typeof window !== "undefined") {
      for (const timer of pendingCollectionEntryTimers.values()) {
        window.clearTimeout(timer);
      }
    }
    pendingCollectionEntryTimers.clear();
    pendingCollectionEntryBuffers.clear();
  }

  function flushPendingCollectionEntries(sessionId: string) {
    const timer = pendingCollectionEntryTimers.get(sessionId);
    if (timer !== undefined && typeof window !== "undefined") {
      window.clearTimeout(timer);
    }
    pendingCollectionEntryTimers.delete(sessionId);

    const bufferedEntries = pendingCollectionEntryBuffers.get(sessionId);
    pendingCollectionEntryBuffers.delete(sessionId);
    if (!bufferedEntries || bufferedEntries.length === 0) {
      return;
    }
    if (isPreviewSessionCancelled(sessionId)) {
      return;
    }
    const dialog = getDialogByCollectionSessionId(sessionId);
    if (!dialog) {
      return;
    }

    const isBilibiliSpaceDialog = isBilibiliSpaceSourceUrl(dialog.sourceUrl);
    const hasCollectionTitle = (entry: VideoPreviewEntry) => Boolean(entry.collectionTitle?.trim());
    const sameCollectionEntry = (left: VideoPreviewEntry, right: VideoPreviewEntry) => (
      left.url === right.url
      && (left.favoriteFolderTitle?.trim() || "") === (right.favoriteFolderTitle?.trim() || "")
      && (left.collectionKind?.trim() || "") === (right.collectionKind?.trim() || "")
      && (left.collectionTitle?.trim() || "") === (right.collectionTitle?.trim() || "")
    );
    const mergeCollectionEntriesBatch = (
      currentEntries: VideoPreviewEntry[],
      incomingEntries: VideoPreviewEntry[]
    ) => {
      let mergedEntries = [...currentEntries];
      for (const nextEntry of incomingEntries) {
        const nextHasCollectionTitle = hasCollectionTitle(nextEntry);
        let replaced = false;
        const nextList: VideoPreviewEntry[] = [];

        for (const entry of mergedEntries) {
          if (entry.url !== nextEntry.url) {
            nextList.push(entry);
            continue;
          }

          if (sameCollectionEntry(entry, nextEntry)) {
            if (!replaced) {
              nextList.push(nextEntry);
              replaced = true;
            }
            continue;
          }

          if (isBilibiliSpaceDialog) {
            nextList.push(entry);
            continue;
          }

          const currentHasCollectionTitle = hasCollectionTitle(entry);
          if (nextHasCollectionTitle && !currentHasCollectionTitle) {
            continue;
          }

          if (!nextHasCollectionTitle && currentHasCollectionTitle) {
            nextList.push(entry);
            replaced = true;
            continue;
          }

          nextList.push(entry);
        }

        if (!replaced) {
          nextList.push(nextEntry);
        }

        mergedEntries = nextList;
      }
      return mergedEntries;
    };

    const firstEntry = bufferedEntries[0];
    const shouldRefreshPreviewOptions = dialog.collectionEntries.length === 0
      && dialogPreviewNeedsOptionRefresh(dialog)
      && Boolean(firstEntry?.url.trim())
      && !dialogPreviewRefreshVersions.has(dialog.id);
    let nextEntryCount = dialog.collectionEntries.length;
    let nextTotalCount = dialog.collectionTotalCount;

    updateDialogItem(dialog.id, (current) => {
      const nextEntries = mergeCollectionEntriesBatch(current.collectionEntries, bufferedEntries);
      const validSelectionKeys = new Set(nextEntries.map((entry) => collectionEntrySelectionKey(entry)));
      let selectAll = current.collectionSelectAll;
      let selectedSet = new Set(current.selectedCollectionUrls);
      for (const incoming of bufferedEntries) {
        const nextEntryKey = collectionEntrySelectionKey(incoming);
        const matchedSourceEntry = selectAll
          && isMatchedBilibiliCollectionEntry(current.sourceUrl, incoming.url);
        if (matchedSourceEntry) {
          selectedSet = new Set([nextEntryKey]);
          selectAll = false;
        } else if (selectAll) {
          selectedSet.add(nextEntryKey);
        }
      }
      const prunedSelected = [...selectedSet].filter((key) => validSelectionKeys.has(key));
      nextEntryCount = nextEntries.length;
      nextTotalCount = current.collectionTotalCount || current.videoPreview?.entryCount || 0;
      const nextParsedCount = Math.max(current.collectionParsedCount, nextEntries.length);
      return {
        ...current,
        collectionEntries: nextEntries,
        collectionParsedCount: nextParsedCount,
        selectedCollectionUrls: prunedSelected,
        collectionSelectAll: selectAll
      };
    });

    if (shouldShowParseTask(dialog.sourceUrl) && nextEntryCount > 0) {
      const streamingMessage = nextTotalCount > 0 && nextTotalCount >= nextEntryCount
        ? `正在加载合集列表：已获取 ${nextEntryCount}/${nextTotalCount} 个视频…`
        : `正在加载合集列表：已获取 ${nextEntryCount} 个视频…`;
      updateCollectionParseTask(sessionId, (current) => ({
        sessionId: current.previewSessionId,
        url: current.sourceUrl,
        progress: nextTotalCount > 0
          ? Math.max(84, Math.min(99, Math.round(84 + (nextEntryCount / nextTotalCount) * 15)))
          : Math.max(84, current.parseProgress),
        message: streamingMessage,
        status: "running"
      }));
    }
    if (shouldRefreshPreviewOptions && firstEntry) {
      void refreshDialogPreviewEstimateForUrl(dialog.id, firstEntry.url);
    }
    revealCollectionDialogEarly(dialog.id);
  }

  /** 处理合集条目逐个到达时的状态更新（首条立即刷入，后续按 75ms 批量合并，避免大合集 O(N²) 卡顿）。 */
  function onCollectionEntry(payload: CollectionEntryEvent) {
    if (isPreviewSessionCancelled(payload.sessionId)) {
      clearPendingCollectionEntryBuffer(payload.sessionId);
      return;
    }
    const dialog = getDialogByCollectionSessionId(payload.sessionId);
    if (!dialog) return;

    const buffer = pendingCollectionEntryBuffers.get(payload.sessionId) ?? [];
    buffer.push(payload.entry);
    pendingCollectionEntryBuffers.set(payload.sessionId, buffer);

    if (dialog.collectionEntries.length === 0 || typeof window === "undefined") {
      flushPendingCollectionEntries(payload.sessionId);
      return;
    }

    if (!pendingCollectionEntryTimers.has(payload.sessionId)) {
      const timer = window.setTimeout(() => {
        flushPendingCollectionEntries(payload.sessionId);
      }, COLLECTION_ENTRY_BATCH_DELAY_MS);
      pendingCollectionEntryTimers.set(payload.sessionId, timer);
    }
  }

  /** 处理合集解析进度事件。 */
  function onCollectionProgress(payload: CollectionProgressEvent) {
    if (isPreviewSessionCancelled(payload.sessionId)) return;
    const dialog = getDialogByCollectionSessionId(payload.sessionId);
    if (!dialog) return;
    const effectiveCurrent = Math.max(payload.current, dialog.collectionEntries.length);
    const trimmedMessage = payload.message.trim();
    const displayMessage = trimmedMessage && !trimmedMessage.startsWith("当前已解析数")
      ? trimmedMessage
      : payload.total > 0 && payload.total >= effectiveCurrent
        ? `正在加载合集列表：已获取 ${effectiveCurrent}/${payload.total} 个视频…`
        : effectiveCurrent > 0
          ? `正在加载合集列表：已获取 ${effectiveCurrent} 个视频…`
          : "正在获取合集视频列表…";
    updateDialogItem(dialog.id, (current) => ({
      ...current,
      parseProgress: Math.max(84, Math.min(100, payload.progress)),
      parseMessage: displayMessage,
      collectionParsedCount: Math.max(payload.current, current.collectionEntries.length),
      collectionTotalCount: payload.total
    }));
    if (!shouldShowParseTask(dialog.sourceUrl)) return;
    updateCollectionParseTask(payload.sessionId, (current) => ({
      sessionId: current.previewSessionId,
      url: current.sourceUrl,
      progress: Math.max(84, Math.min(100, payload.progress)),
      message: displayMessage,
      status: "running"
    }));
  }

  /** 处理合集解析完成事件。 */
  function onCollectionDone(payload: CollectionDoneEvent) {
    if (isPreviewSessionCancelled(payload.sessionId)) {
      clearPendingCollectionEntryBuffer(payload.sessionId);
      return;
    }
    flushPendingCollectionEntries(payload.sessionId);
    const currentDialog = getDialogByCollectionSessionId(payload.sessionId);
    const doneMessage = payload.total > 0
      ? `合集解析完成（共 ${payload.total} 个视频）`
      : "合集解析完成";
    const dialog = currentDialog && shouldShowParseTask(currentDialog.sourceUrl)
      ? updateCollectionParseTask(payload.sessionId, (current) => ({
        sessionId: current.previewSessionId,
        url: current.sourceUrl,
        progress: 100,
        message: doneMessage,
        status: "done"
      }))
      : currentDialog;
    if (!dialog) return;

    updateDialogItem(dialog.id, (current) => {
      const singleEntryUrl = payload.total === 1
        ? current.collectionEntries[0]?.url?.trim() || ""
        : "";
      const nextDownloadCollection = payload.total > 1
        ? true
        : (payload.total === 1 && Boolean(singleEntryUrl) ? false : current.downloadCollection);
      return {
        ...current,
        sourceUrl: singleEntryUrl || current.sourceUrl,
        parseProgress: 100,
        parseMessage: doneMessage,
        collectionSessionId: null,
        parsingCollection: false,
        collectionParsedCount: payload.total,
        collectionTotalCount: payload.total,
        downloadCollection: nextDownloadCollection,
        videoPreview: current.videoPreview
          ? {
            ...current.videoPreview,
            isCollection: nextDownloadCollection,
            entryCount: payload.total > 0 ? payload.total : current.videoPreview.entryCount
          }
          : (
            isYoutubeSourceUrl(current.sourceUrl)
              && !isYoutubeChannelSourceUrl(current.sourceUrl)
              && current.collectionEntries.length > 0
              ? {
                ...createPendingPreview(
                  current.customTitle.trim()
                  || current.collectionEntries[0]?.collectionTitle
                  || current.sourceUrl,
                  payload.total > 1
                ),
                collectionTitle: current.collectionEntries[0]?.collectionTitle
                  || current.customTitle.trim()
                  || undefined,
                entryCount: payload.total > 0 ? payload.total : undefined
              }
              : current.videoPreview
          )
      };
    });
    void syncDownloadDialog(dialog.id);
    const updatedDialog = getDialogItem(dialog.id);
    if (
      updatedDialog
      && dialogPreviewNeedsOptionRefresh(updatedDialog)
      && updatedDialog.collectionEntries.length > 0
      && !isYoutubeChannelSourceUrl(updatedDialog.sourceUrl)
    ) {
      if (dialogPreviewRefreshVersions.has(updatedDialog.id)) {
        releaseActivePreviewUrl(dialog.id);
        clearCancelledPreviewSession(payload.sessionId);
        if (updatedDialog.open) {
          removeParseTask(dialog.id);
        } else {
          maybeOpenDialog(dialog.id);
        }
        return;
      }
      releaseActivePreviewUrl(dialog.id);
      clearCancelledPreviewSession(payload.sessionId);
      if (updatedDialog.open) {
        removeParseTask(dialog.id);
      }
      void refreshDialogPreviewEstimateForUrl(
        updatedDialog.id,
        updatedDialog.collectionEntries[0].url
      );
      return;
    }
    if (
      updatedDialog
      && updatedDialog.open
      && isYoutubeChannelSourceUrl(updatedDialog.sourceUrl)
      && dialogPreviewNeedsOptionRefresh(updatedDialog)
      && updatedDialog.collectionEntries.length > 0
    ) {
      void refreshDialogPreviewEstimateForUrl(
        updatedDialog.id,
        updatedDialog.collectionEntries[0].url
      );
    }
    releaseActivePreviewUrl(dialog.id);
    clearCancelledPreviewSession(payload.sessionId);
    if (getDialogItem(dialog.id)?.open) {
      removeParseTask(dialog.id);
      return;
    }
    maybeOpenDialog(dialog.id);
  }

  /** 处理合集解析失败事件。 */
  function onCollectionError(payload: CollectionErrorEvent) {
    if (isPreviewSessionCancelled(payload.sessionId)) {
      clearPendingCollectionEntryBuffer(payload.sessionId);
      return;
    }
    flushPendingCollectionEntries(payload.sessionId);
    const dialog = getDialogByCollectionSessionId(payload.sessionId);
    if (!dialog) return;

    if (payload.message === "解析已取消") {
      releaseActivePreviewUrl(dialog.id);
      downloadDialogs.value = downloadDialogs.value.filter((item) => item.id !== dialog.id);
      removeParseTask(dialog.id);
      return;
    }

    if (payload.message === "未找到合集视频条目") {
      updateDialogItem(dialog.id, (current) => ({
        ...current,
        parseProgress: 100,
        parseMessage: "未找到合集视频条目",
        collectionSessionId: null,
        parsingCollection: false
      }));
      releaseActivePreviewUrl(dialog.id);
      maybeOpenDialog(dialog.id);
      return;
    }

    updateDialogItem(dialog.id, (current) => ({
      ...current,
      parseProgress: 100,
      parseMessage: payload.message,
      collectionSessionId: null,
      parsingCollection: false,
      collectionParsedCount: 0,
      collectionTotalCount: 0,
      collectionParseError: payload.message,
      open: true
    }));
    if (shouldOpenDetachedPreviewWindow()) {
      void openDetachedDownloadDialog(dialog.id);
    }
    releaseActivePreviewUrl(dialog.id);
    removeParseTask(dialog.id);
    clearCancelledPreviewSession(payload.sessionId);
  }

  /** 处理普通预览解析进度事件。 */
  function onPreviewProgress(payload: PreviewProgressEvent) {
    if (isPreviewSessionCancelled(payload.sessionId)) return;
    if (payload.message.startsWith("yt-dlp")) {
      return;
    }
    updateDialogItem(payload.sessionId, (current) => ({
      ...current,
      parseProgress: payload.progress,
      parseMessage: payload.message
    }));
    if (!shouldShowParseTask(payload.url)) return;
    removeLocalParsePlaceholderByUrl(payload.url, payload.sessionId);
    upsertParseTask({
      sessionId: payload.sessionId,
      url: payload.url,
      progress: payload.progress,
      message: payload.message,
      status: "running"
    });
  }

  /** 处理普通预览解析完成事件。 */
  function onPreviewDone(payload: PreviewDoneEvent) {
    if (isPreviewSessionCancelled(payload.sessionId)) return;
    removeLocalParsePlaceholderByUrl(payload.url, payload.sessionId);
    const dialog = getDialogItem(payload.sessionId);
    const waitingCollection = Boolean(dialog?.downloadCollection && dialog?.parsingCollection);
    if (shouldShowParseTask(payload.url)) {
      upsertParseTask({
        sessionId: payload.sessionId,
        url: payload.url,
        progress: waitingCollection ? 84 : 100,
        message: waitingCollection ? "视频信息已获取，正在解析合集列表" : "解析完成",
        status: waitingCollection ? "running" : "done"
      });
    }

    updateDialogItem(payload.sessionId, (current) => {
      if (
        isYoutubeChannelSourceUrl(current.sourceUrl)
        && current.videoPreview?.heroMetrics?.length
        && !payload.preview.heroMetrics?.length
      ) {
        return current;
      }
      const mergedChannelProfile = isYoutubeChannelSourceUrl(current.sourceUrl)
        ? mergeChannelPreviewProfile(current.videoPreview, payload.preview)
        : null;
      const preserveYoutubeChannelIdentity = shouldPreserveYoutubeChannelIdentity(
        current.sourceUrl,
        current.downloadCollection,
        current.videoPreview
      );
      const preserveProfileTitle = Boolean(
        preserveYoutubeChannelIdentity
        || (
          (current.downloadCollection && mergedChannelProfile?.preserveExisting)
          || (
            current.downloadCollection
            && current.videoPreview?.heroMetrics?.length
            && !payload.preview.heroMetrics?.length
          )
        )
      );
      const preserveProfileThumbnail = Boolean(
        preserveYoutubeChannelIdentity
        || (
          mergedChannelProfile?.preserveExisting
          || (
            current.videoPreview?.heroMetrics?.length
            && !payload.preview.heroMetrics?.length
          )
        )
      );
      const userEditedTitle = current.customTitle.trim();
      return syncDialogOptions(current, {
        ...payload.preview,
        title: userEditedTitle
          ? userEditedTitle
          : preserveProfileTitle
            ? (current.videoPreview?.title ?? mergedChannelProfile?.mergedTitle ?? payload.preview.title)
            : (mergedChannelProfile?.mergedTitle ?? payload.preview.title ?? current.videoPreview?.title),
        collectionTitle: (current.downloadCollection && userEditedTitle)
          ? userEditedTitle
          : (payload.preview.collectionTitle ?? current.videoPreview?.collectionTitle),
        collectionId: payload.preview.collectionId ?? current.videoPreview?.collectionId,
        entryTitle: (!current.downloadCollection && userEditedTitle)
          ? userEditedTitle
          : (payload.preview.entryTitle ?? current.videoPreview?.entryTitle),
        avId: payload.preview.avId ?? current.videoPreview?.avId,
        bvId: payload.preview.bvId ?? current.videoPreview?.bvId,
        cid: payload.preview.cid ?? current.videoPreview?.cid,
        uploader: payload.preview.uploader ?? current.videoPreview?.uploader,
        uploaderUid: payload.preview.uploaderUid ?? current.videoPreview?.uploaderUid,
        thumbnail: preserveProfileThumbnail
          ? (current.videoPreview?.thumbnail ?? mergedChannelProfile?.mergedThumbnail ?? payload.preview.thumbnail)
          : (mergedChannelProfile?.mergedThumbnail ?? payload.preview.thumbnail ?? current.videoPreview?.thumbnail),
        duration: payload.preview.duration ?? current.videoPreview?.duration,
        publishedAt: mergedChannelProfile?.mergedPublishedAt ?? (payload.preview.publishedAt ?? current.videoPreview?.publishedAt),
        heroMetrics: mergedChannelProfile?.mergedHeroMetrics ?? (payload.preview.heroMetrics ?? current.videoPreview?.heroMetrics),
        isCollection: payload.preview.isCollection ?? current.videoPreview?.isCollection,
        entryCount: payload.preview.entryCount ?? current.videoPreview?.entryCount
      });
    });
    updateDialogItem(payload.sessionId, (current) => ({
      ...current,
      parseProgress: waitingCollection ? 84 : 100,
      parseMessage: waitingCollection ? "视频信息已获取，正在解析合集列表" : "解析完成"
    }));
    if (!waitingCollection) {
      const updatedDialog = getDialogItem(payload.sessionId);
      if (
        updatedDialog
        && isYoutubeChannelSourceUrl(updatedDialog.sourceUrl)
        && updatedDialog.downloadCollection
        && updatedDialog.collectionEntries.length > 0
        && dialogPreviewNeedsOptionRefresh(updatedDialog)
      ) {
        void refreshDialogPreviewEstimateForUrl(
          updatedDialog.id,
          updatedDialog.collectionEntries[0].url
        );
        return;
      }
      releaseActivePreviewUrl(payload.sessionId);
      maybeOpenDialog(payload.sessionId);
      clearCancelledPreviewSession(payload.sessionId);
    }
  }

  /** 处理普通预览解析失败事件。 */
  function onPreviewError(payload: PreviewErrorEvent) {
    if (isPreviewSessionCancelled(payload.sessionId)) return;
    removeLocalParsePlaceholderByUrl(payload.url, payload.sessionId);
    const dialog = getDialogItem(payload.sessionId);
    if (dialog) {
      updateDialogItem(payload.sessionId, (current) => ({
        ...current,
        parseProgress: 100,
        parseMessage: payload.message
      }));
    }
    const preserveCollectionFlow = Boolean(
      dialog?.downloadCollection
      && dialog?.sourceUrl
      && (
        isBilibiliSpaceSourceUrl(dialog.sourceUrl)
        || isBilibiliPugvSpaceSourceUrl(dialog.sourceUrl)
        || isBilibiliBangumiSpaceSourceUrl(dialog.sourceUrl)
        || isBilibiliBangumiSourceUrl(dialog.sourceUrl)
      )
    );
    if (shouldShowParseTask(payload.url)) {
      upsertParseTask({
        sessionId: payload.sessionId,
        url: payload.url,
        progress: 100,
        message: payload.message,
        status: "error"
      });
    }

    if (payload.message === "解析已取消") {
      removeParseTask(payload.sessionId);
      releaseActivePreviewUrl(payload.sessionId);
      downloadDialogs.value = downloadDialogs.value.filter((item) => item.id !== payload.sessionId);
      clearCancelledPreviewSession(payload.sessionId);
      return;
    }

    if (isYoutubeSourceUrl(payload.url)) {
      raiseYoutubeVerificationPrompt(payload.url, payload.message);
    }

    if (preserveCollectionFlow && dialog) {
      updateDialogItem(dialog.id, (current) => ({
        ...current,
        videoPreview: current.videoPreview ?? createPendingPreview(
          current.customTitle.trim() || current.sourceUrl,
          true
        )
      }));
      actionMessage.value = payload.message;
      appendLog(`读取视频详情失败，继续解析合集: ${payload.message}`);
      return;
    }

    actionMessage.value = payload.message;
    appendLog(`读取视频详情失败: ${payload.message}`);
    releaseActivePreviewUrl(payload.sessionId);
    downloadDialogs.value = downloadDialogs.value.filter((item) => item.id !== payload.sessionId);
    clearCancelledPreviewSession(payload.sessionId);
  }

  return {
    onCollectionEntry,
    onCollectionProgress,
    onCollectionDone,
    onCollectionError,
    onPreviewProgress,
    onPreviewDone,
    onPreviewError,
    clearPendingCollectionEntryBuffer,
    clearAllPendingCollectionEntryBuffers
  };
}
