import { computed, onScopeDispose, ref, watch, type Ref } from "vue";
import type { DownloadTask, ParseTaskItem } from "../../downloader/types";

export interface YoutubeVerificationPrompt {
  url: string;
  message: string;
}

type BannerTask = DownloadTask | ParseTaskItem;

interface UseYoutubeVerificationBannerOptions {
  parseTasks: Ref<ParseTaskItem[]>;
  visibleTasks: Ref<DownloadTask[]>;
  downloadingTasks: Ref<DownloadTask[]>;
  completedTasks: Ref<DownloadTask[]>;
  failedTasks: Ref<DownloadTask[]>;
  selectedTaskId: Ref<string | null>;
  searchForm: { url: string };
  youtubeVerificationPrompt: Ref<YoutubeVerificationPrompt | null>;
  dismissYoutubeVerificationPrompt: () => void;
  openYoutubeLoginPage: (provider: "google" | "youtube") => Promise<void>;
}

/**
 * 判断文本是否包含 YouTube 人机验证提示特征。
 */
export function hasYoutubeBotGuardText(value?: string) {
  if (!value) return false;
  const normalized = value
    .toLowerCase()
    .replace(/[\u2018\u2019]/g, "'")
    .replace(/\s+/g, " ")
    .trim();
  return normalized.includes("sign in to confirm you're not a bot");
}

function getTaskId(task: BannerTask) {
  return "id" in task ? task.id : task.sessionId;
}

function getTaskStatusMessage(task: BannerTask) {
  if ("lastErrorMessage" in task || "lastMessage" in task) {
    return task.lastErrorMessage || task.lastMessage || "";
  }
  return "message" in task ? task.message || "" : "";
}

function isYoutubeTask(task: BannerTask) {
  return task.url.includes("youtube.com") || task.url.includes("youtu.be");
}

export function useYoutubeVerificationBanner(options: UseYoutubeVerificationBannerOptions) {
  const {
    parseTasks,
    visibleTasks,
    downloadingTasks,
    completedTasks,
    failedTasks,
    selectedTaskId,
    searchForm,
    youtubeVerificationPrompt,
    dismissYoutubeVerificationPrompt,
    openYoutubeLoginPage
  } = options;

  const youtubeBotGuardDetected = computed(() => (
    downloadingTasks.value.some((task) => hasYoutubeBotGuardText(task.lastErrorMessage) || hasYoutubeBotGuardText(task.lastMessage))
    || completedTasks.value.some((task) => hasYoutubeBotGuardText(task.lastErrorMessage) || hasYoutubeBotGuardText(task.lastMessage))
    || failedTasks.value.some((task) => hasYoutubeBotGuardText(task.lastErrorMessage) || hasYoutubeBotGuardText(task.lastMessage))
  ));
  const youtubeVerificationBannerDismissed = ref(false);
  const youtubeVerificationDialogPosition = ref<{ x: number; y: number } | null>(null);
  const youtubeVerificationDialogDragging = ref(false);
  const youtubeLoginWindowOpening = ref(false);
  let youtubeVerificationPointerId: number | null = null;
  let youtubeVerificationDragOffsetX = 0;
  let youtubeVerificationDragOffsetY = 0;

  const youtubeBotGuardSignature = computed(() => {
    const matchedDownloadingTasks = downloadingTasks.value
      .filter((task) => hasYoutubeBotGuardText(task.lastErrorMessage) || hasYoutubeBotGuardText(task.lastMessage))
      .map((task) => `${task.id}:${task.url}:${task.lastErrorMessage || task.lastMessage || ""}`);
    const matchedCompletedTasks = completedTasks.value
      .filter((task) => hasYoutubeBotGuardText(task.lastErrorMessage) || hasYoutubeBotGuardText(task.lastMessage))
      .map((task) => `${task.id}:${task.url}:${task.lastErrorMessage || task.lastMessage || ""}`);
    const matchedFailedTasks = failedTasks.value
      .filter((task) => hasYoutubeBotGuardText(task.lastErrorMessage) || hasYoutubeBotGuardText(task.lastMessage))
      .map((task) => `${task.id}:${task.url}:${task.lastErrorMessage || task.lastMessage || ""}`);
    return [...matchedDownloadingTasks, ...matchedCompletedTasks, ...matchedFailedTasks]
      .filter(Boolean)
      .join("|");
  });

  const currentYoutubeVerificationUrl = computed(() => {
    const promptUrl = youtubeVerificationPrompt.value?.url?.trim();
    if (promptUrl) {
      return promptUrl;
    }

    const allTasks: BannerTask[] = [
      ...parseTasks.value,
      ...visibleTasks.value,
      ...downloadingTasks.value,
      ...completedTasks.value,
      ...failedTasks.value
    ];
    const selectedTask = selectedTaskId.value
      ? allTasks.find((task) => getTaskId(task) === selectedTaskId.value)
      : undefined;
    if (selectedTask?.url && isYoutubeTask(selectedTask)) {
      return selectedTask.url;
    }

    const guardedTask = allTasks.find((task) => (
      hasYoutubeBotGuardText(getTaskStatusMessage(task))
      && isYoutubeTask(task)
    ));
    if (guardedTask?.url) {
      return guardedTask.url;
    }

    const fallbackYoutubeTask = allTasks.find((task) => isYoutubeTask(task));
    if (youtubeBotGuardDetected.value && fallbackYoutubeTask?.url) {
      return fallbackYoutubeTask.url;
    }

    return searchForm.url;
  });

  const canOpenYoutubeVerificationShortcut = computed(() => {
    const normalizedUrl = currentYoutubeVerificationUrl.value.trim().toLowerCase();
    return normalizedUrl.includes("youtube.com") || normalizedUrl.includes("youtu.be");
  });

  const showYoutubeVerificationBanner = computed(() => (
    (
      Boolean(youtubeVerificationPrompt.value)
      || youtubeBotGuardDetected.value
    )
    && canOpenYoutubeVerificationShortcut.value
    && !youtubeVerificationBannerDismissed.value
  ));

  const youtubeVerificationDialogStyle = computed(() => {
    const position = youtubeVerificationDialogPosition.value;
    if (!position) {
      return {
        left: "50%",
        top: "50%",
        transform: "translate(-50%, -50%)"
      };
    }

    return {
      left: `${position.x}px`,
      top: `${position.y}px`,
      transform: "none"
    };
  });

  function clampYoutubeVerificationDialogPosition(x: number, y: number) {
    const innerWidth = typeof window !== "undefined" ? window.innerWidth : 1280;
    const innerHeight = typeof window !== "undefined" ? window.innerHeight : 800;
    const dialogWidth = Math.min(560, innerWidth - 32);
    const dialogHeight = 240;
    const minX = 16;
    const minY = 16;
    const maxX = Math.max(16, innerWidth - dialogWidth - 16);
    const maxY = Math.max(16, innerHeight - dialogHeight - 16);
    return {
      x: Math.min(Math.max(minX, x), maxX),
      y: Math.min(Math.max(minY, y), maxY)
    };
  }

  function stopYoutubeVerificationDrag() {
    youtubeVerificationDialogDragging.value = false;
    youtubeVerificationPointerId = null;
  }

  function handleYoutubeVerificationPointerMove(event: PointerEvent) {
    if (!youtubeVerificationDialogDragging.value || youtubeVerificationPointerId !== event.pointerId) {
      return;
    }

    youtubeVerificationDialogPosition.value = clampYoutubeVerificationDialogPosition(
      event.clientX - youtubeVerificationDragOffsetX,
      event.clientY - youtubeVerificationDragOffsetY
    );
  }

  function handleYoutubeVerificationPointerUp(event: PointerEvent) {
    if (youtubeVerificationPointerId !== event.pointerId) {
      return;
    }
    stopYoutubeVerificationDrag();
  }

  function startYoutubeVerificationDrag(event: PointerEvent) {
    if (event.button !== 0) return;
    const target = event.currentTarget as HTMLElement | null;
    if (!target) return;

    const dialog = target.closest(".youtube-verify-dialog") as HTMLElement | null;
    if (!dialog) return;

    const rect = dialog.getBoundingClientRect();
    const nextPosition = youtubeVerificationDialogPosition.value ?? {
      x: rect.left,
      y: rect.top
    };
    youtubeVerificationDialogPosition.value = nextPosition;
    youtubeVerificationPointerId = event.pointerId;
    youtubeVerificationDragOffsetX = event.clientX - nextPosition.x;
    youtubeVerificationDragOffsetY = event.clientY - nextPosition.y;
    youtubeVerificationDialogDragging.value = true;
  }

  watch(youtubeBotGuardSignature, (signature) => {
    if (!signature) {
      youtubeVerificationBannerDismissed.value = false;
      return;
    }
    if (youtubeBotGuardDetected.value) {
      youtubeVerificationBannerDismissed.value = false;
    }
  });

  watch(youtubeVerificationPrompt, (prompt) => {
    if (prompt) {
      youtubeVerificationBannerDismissed.value = false;
    }
  });

  watch(showYoutubeVerificationBanner, (visible) => {
    if (visible) {
      youtubeVerificationDialogPosition.value = null;
    } else {
      stopYoutubeVerificationDrag();
    }
  });

  function closeYoutubeVerificationBanner() {
    dismissYoutubeVerificationPrompt();
    youtubeVerificationBannerDismissed.value = true;
  }

  async function openYoutubeAccountLoginFromBanner() {
    if (youtubeLoginWindowOpening.value) {
      return;
    }

    youtubeLoginWindowOpening.value = true;
    try {
      await openYoutubeLoginPage("google");
    } finally {
      youtubeLoginWindowOpening.value = false;
    }
  }

  if (typeof window !== "undefined") {
    window.addEventListener("pointermove", handleYoutubeVerificationPointerMove);
    window.addEventListener("pointerup", handleYoutubeVerificationPointerUp);
    window.addEventListener("pointercancel", handleYoutubeVerificationPointerUp);
  }

  onScopeDispose(() => {
    if (typeof window !== "undefined") {
      window.removeEventListener("pointermove", handleYoutubeVerificationPointerMove);
      window.removeEventListener("pointerup", handleYoutubeVerificationPointerUp);
      window.removeEventListener("pointercancel", handleYoutubeVerificationPointerUp);
    }
  });

  return {
    youtubeVerificationDialogDragging,
    youtubeLoginWindowOpening,
    currentYoutubeVerificationUrl,
    showYoutubeVerificationBanner,
    youtubeVerificationDialogStyle,
    startYoutubeVerificationDrag,
    closeYoutubeVerificationBanner,
    openYoutubeAccountLoginFromBanner
  };
}
