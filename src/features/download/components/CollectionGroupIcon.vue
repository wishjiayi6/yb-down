<script setup lang="ts">
export type CollectionGroupIconKind =
  | "home"
  | "video"
  | "collection"
  | "favorite"
  | "bangumi"
  | "course"
  | "shorts"
  | "yt-home"
  | "yt-video"
  | "yt-playlist";

defineProps<{
  kind: CollectionGroupIconKind;
}>();
</script>

<template>
  <span class="collection-group-icon" :class="`is-${kind}`" aria-hidden="true">
    <!-- B站主页：翠绿小房子 + 微笑 -->
    <svg v-if="kind === 'home'" viewBox="0 0 24 24" fill="none">
      <path
        d="M3.8 11.4L11.2 4.9a1.2 1.2 0 0 1 1.6 0l7.4 6.5"
        stroke="currentColor"
        stroke-width="2"
        stroke-linecap="round"
        stroke-linejoin="round"
      />
      <path
        d="M6.2 10.6v7.1a2.1 2.1 0 0 0 2.1 2.1h7.4a2.1 2.1 0 0 0 2.1-2.1v-7.1"
        stroke="currentColor"
        stroke-width="2"
        stroke-linecap="round"
        stroke-linejoin="round"
      />
      <path
        d="M9.6 14.1c.65.92 1.45 1.4 2.4 1.4s1.75-.48 2.4-1.4"
        stroke="currentColor"
        stroke-width="1.95"
        stroke-linecap="round"
      />
    </svg>

    <!-- 投稿 / 普通视频：B站天蓝小电视 -->
    <svg v-else-if="kind === 'video'" viewBox="0 0 24 24" fill="none">
      <path d="M8.2 4.2l2.6 2.8m5-2.8l-2.6 2.8" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" />
      <rect x="3.5" y="7" width="17" height="12.5" rx="3.5" stroke="currentColor" stroke-width="1.9" />
      <path d="M9.6 13.4c.65.95 1.45 1.45 2.4 1.45s1.75-.5 2.4-1.45" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" />
    </svg>

    <!-- 合集和系列 / 播放列表：浅蓝三层菱形 -->
    <svg v-else-if="kind === 'collection'" viewBox="0 0 24 24" fill="none">
      <path d="M12 4.2L4.2 8.4L12 12.6L19.8 8.4L12 4.2Z" stroke="currentColor" stroke-width="1.9" stroke-linejoin="round" />
      <path d="M4.6 12.4L12 16.4L19.4 12.4" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" />
      <path d="M4.6 16.2L12 20.2L19.4 16.2" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" />
    </svg>

    <!-- 收藏 / 收藏夹：琥珀金五角星 -->
    <svg v-else-if="kind === 'favorite'" viewBox="0 0 24 24" fill="none">
      <path
        d="M12 3.8l2.55 5.16 5.7.83-4.12 4.02.97 5.68L12 16.8l-5.1 2.69.97-5.68-4.12-4.02 5.7-.83L12 3.8z"
        stroke="currentColor"
        stroke-width="1.85"
        stroke-linejoin="round"
      />
      <path d="M10.1 12.7c.5.62 1.13.92 1.9.92s1.4-.3 1.9-.92" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" />
    </svg>

    <!-- 追番 / 追剧：珊瑚粉红爱心 -->
    <svg v-else-if="kind === 'bangumi'" viewBox="0 0 24 24" fill="none">
      <path
        d="M12 19.6c-.3 0-.6-.1-.84-.3C7.2 16.1 4 13.1 4 9.35A4.6 4.6 0 0 1 8.6 4.75c1.5 0 2.74.73 3.4 1.85.66-1.12 1.9-1.85 3.4-1.85A4.6 4.6 0 0 1 20 9.35c0 3.75-3.2 6.75-7.16 9.95-.24.2-.54.3-.84.3z"
        stroke="currentColor"
        stroke-width="1.9"
        stroke-linejoin="round"
      />
    </svg>

    <!-- 课堂 / 章节：翠绿翻开书本 -->
    <svg v-else-if="kind === 'course'" viewBox="0 0 24 24" fill="none">
      <path
        d="M12 6.4C10.4 5.2 8.2 4.8 4.6 5.2a1.2 1.2 0 0 0-1.1 1.2v11.1c0 .7.6 1.25 1.3 1.18 3.2-.34 5.4.12 7.2 1.32 1.8-1.2 4-1.66 7.2-1.32.7.07 1.3-.48 1.3-1.18V6.4a1.2 1.2 0 0 0-1.1-1.2c-3.6-.4-5.8 0-7.4 1.2z"
        stroke="currentColor"
        stroke-width="1.85"
        stroke-linejoin="round"
      />
      <path d="M12 6.4v13.6" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" />
      <path d="M6.6 9.4h2.6M6.6 12.6h2.6M14.8 9.4h2.6M14.8 12.6h2.6" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" />
    </svg>

    <!-- YouTube 频道主页：YouTube 红房子 + 播放三角 -->
    <svg v-else-if="kind === 'yt-home'" viewBox="0 0 24 24" fill="none">
      <path
        d="M3.8 11.4L11.2 4.9a1.2 1.2 0 0 1 1.6 0l7.4 6.5"
        stroke="currentColor"
        stroke-width="2"
        stroke-linecap="round"
        stroke-linejoin="round"
      />
      <path
        d="M6.2 10.6v7.1a2.1 2.1 0 0 0 2.1 2.1h7.4a2.1 2.1 0 0 0 2.1-2.1v-7.1"
        stroke="currentColor"
        stroke-width="2"
        stroke-linecap="round"
        stroke-linejoin="round"
      />
      <path d="M10.4 11.8l4.1 2.3-4.1 2.3v-4.6z" fill="currentColor" />
    </svg>

    <!-- YouTube 普通视频：YouTube 红圆角播放框 -->
    <svg v-else-if="kind === 'yt-video'" viewBox="0 0 24 24" fill="none">
      <rect x="2.8" y="5.2" width="18.4" height="13.6" rx="4.2" stroke="currentColor" stroke-width="1.9" />
      <path d="M10.1 9.2l5.2 2.8-5.2 2.8V9.2z" fill="currentColor" />
    </svg>

    <!-- YouTube 播放列表：三条列表线 + 右下播放三角 -->
    <svg v-else-if="kind === 'yt-playlist'" viewBox="0 0 24 24" fill="none">
      <path d="M4 6.5h13.5M4 11.5h13.5M4 16.5h8.5" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" />
      <path d="M15.6 14.3l4.6 2.7-4.6 2.7v-5.4z" fill="currentColor" />
    </svg>

    <!-- YouTube Shorts：红竖屏播放 -->
    <svg v-else viewBox="0 0 24 24" fill="none">
      <rect x="6.2" y="3.5" width="11.6" height="17" rx="3.2" stroke="currentColor" stroke-width="1.9" />
      <path d="M10.4 9.2l4.5 2.8-4.5 2.8V9.2z" fill="currentColor" />
    </svg>
  </span>
</template>

<style scoped>
.collection-group-icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 20px;
  height: 20px;
  flex: 0 0 auto;
}

.collection-group-icon svg {
  width: 19px;
  height: 19px;
  display: block;
}

.collection-group-icon.is-home {
  color: #00b578;
}

.collection-group-icon.is-video {
  color: #00aeec;
}

.collection-group-icon.is-collection {
  color: #23ade5;
}

.collection-group-icon.is-favorite {
  color: #f59e0b;
}

.collection-group-icon.is-bangumi {
  color: #fb7299;
}

.collection-group-icon.is-course {
  color: #00b578;
}

.collection-group-icon.is-shorts,
.collection-group-icon.is-yt-home,
.collection-group-icon.is-yt-video,
.collection-group-icon.is-yt-playlist {
  color: #ff0033;
}
</style>
