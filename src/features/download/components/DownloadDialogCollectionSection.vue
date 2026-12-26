<script setup lang="ts">
import type { VideoPreviewEntry } from "../../downloader/types";
import CollectionGroupIcon, { type CollectionGroupIconKind } from "./CollectionGroupIcon.vue";
import DownloadDialogCollectionEntryList from "./DownloadDialogCollectionEntryList.vue";
import type {
  BilibiliFavoriteFolderGroup,
  CollectionEntryGroup,
  CollectionEntryParentGroup
} from "./downloadDialogHelpers";

defineProps<{
  collectionSectionTitle: string;
  collectionSelectAll: boolean;
  collectionEntries: VideoPreviewEntry[];
  hasCollectionEntries: boolean;
  parsingCollection: boolean;
  collectionParseError: string;
  collectionProgressSummary: string;
  isYoutubeSource: boolean;
  isBilibiliPugvSpaceSource: boolean;
  showBilibiliSpaceGroupedCollections: boolean;
  showBilibiliFavoriteGroupedCollections: boolean;
  showYoutubeChannelGroupedCollections: boolean;
  showGroupedCollectionEntries: boolean;
  expandedCollectionGroups: Record<string, boolean>;
  selectedCollectionUrlSet: Set<string>;
  groupedCollectionEntries: CollectionEntryGroup[];
  bilibiliSpaceGroupedCollections: {
    normalGroup: CollectionEntryGroup | null;
    allCollectionsGroup: CollectionEntryParentGroup | null;
    allSeriesGroup: CollectionEntryParentGroup | null;
  };
  bilibiliFavoriteGroupedCollections: BilibiliFavoriteFolderGroup[];
  youtubeChannelGroupedCollections: {
    normalGroups: CollectionEntryGroup[];
    allPlaylistsGroup: CollectionEntryParentGroup | null;
  };
  formatDuration: (value?: number) => string;
  resolveCollectionGroupIconKind: (title: string) => CollectionGroupIconKind;
  shouldFlattenFavoriteFolderNormalGroup: (folderGroup: BilibiliFavoriteFolderGroup) => boolean;
  shouldFlattenFavoriteFolderCollectionGroups: (folderGroup: BilibiliFavoriteFolderGroup) => boolean;
  toggleCollectionGroup: (key: string) => void;
  isCollectionGroupSelected: (group: CollectionEntryGroup) => boolean;
  isCollectionParentGroupSelected: (parentGroup: CollectionEntryParentGroup) => boolean;
  selectedCollectionGroupCount: (group: CollectionEntryGroup) => number;
  selectedCollectionParentGroupCount: (parentGroup: CollectionEntryParentGroup | null) => number;
  handleCollectionGroupSelectAll: (group: CollectionEntryGroup, checked: boolean) => void;
  handleCollectionParentGroupSelectAll: (parentGroup: CollectionEntryParentGroup, checked: boolean) => void;
  isFavoriteFolderSelected: (folderGroup: BilibiliFavoriteFolderGroup) => boolean;
  handleFavoriteFolderSelectAll: (folderGroup: BilibiliFavoriteFolderGroup, checked: boolean) => void;
  onCollectionSelectAllChange: (event: Event) => void;
  onCollectionEntryChange: (event: Event, url: string) => void;
}>();
</script>

<template>
  <section class="dialog-section collection-section">
    <div class="section-head section-head-collection">
      <div class="section-head-copy section-head-copy-inline">
        <span v-if="parsingCollection" class="loading-spinner" aria-hidden="true"></span>
        <p class="section-title-inline">{{ collectionSectionTitle }}</p>
      </div>
      <label class="checkbox collection-select-all">
        <input
          :checked="collectionSelectAll"
          type="checkbox"
          @change="onCollectionSelectAllChange"
        />
        <span>全选</span>
      </label>
    </div>

    <div v-if="showBilibiliSpaceGroupedCollections" class="collection-group-list">
      <section
        v-if="bilibiliSpaceGroupedCollections.normalGroup"
        class="collection-group-panel"
      >
        <div
          class="collection-group-head"
          @click="toggleCollectionGroup(bilibiliSpaceGroupedCollections.normalGroup.key)"
        >
          <button
            type="button"
            class="collection-group-toggle"
            :aria-expanded="expandedCollectionGroups[bilibiliSpaceGroupedCollections.normalGroup.key] ? 'true' : 'false'"
            @click.stop="toggleCollectionGroup(bilibiliSpaceGroupedCollections.normalGroup.key)"
          >
            <span
              class="collection-group-arrow"
              :class="{ 'is-expanded': expandedCollectionGroups[bilibiliSpaceGroupedCollections.normalGroup.key] }"
              aria-hidden="true"
            >
              ▸
            </span>
          </button>
          <div class="collection-group-copy">
            <CollectionGroupIcon kind="video" />
            <span class="section-label">{{ bilibiliSpaceGroupedCollections.normalGroup.title }}</span>
          </div>
          <span class="helper-text collection-group-meta">{{ bilibiliSpaceGroupedCollections.normalGroup.entries.length }} 个视频</span>
          <label class="checkbox collection-group-select-all" @click.stop>
            <input
              :checked="isCollectionGroupSelected(bilibiliSpaceGroupedCollections.normalGroup)"
              type="checkbox"
              @change="handleCollectionGroupSelectAll(bilibiliSpaceGroupedCollections.normalGroup, Boolean(($event.target as HTMLInputElement | null)?.checked))"
            />
            <span>全选</span>
          </label>
        </div>
        <DownloadDialogCollectionEntryList
          v-if="expandedCollectionGroups[bilibiliSpaceGroupedCollections.normalGroup.key]"
          :entries="bilibiliSpaceGroupedCollections.normalGroup.entries"
          :selected-collection-url-set="selectedCollectionUrlSet"
          :is-youtube-source="isYoutubeSource"
          :format-duration="formatDuration"
          :on-collection-entry-change="onCollectionEntryChange"
        />
      </section>

      <section
        v-if="bilibiliSpaceGroupedCollections.allCollectionsGroup"
        class="collection-group-panel"
      >
        <div
          class="collection-group-head"
          @click="toggleCollectionGroup(bilibiliSpaceGroupedCollections.allCollectionsGroup.key)"
        >
          <button
            type="button"
            class="collection-group-toggle"
            :aria-expanded="expandedCollectionGroups[bilibiliSpaceGroupedCollections.allCollectionsGroup.key] ? 'true' : 'false'"
            @click.stop="toggleCollectionGroup(bilibiliSpaceGroupedCollections.allCollectionsGroup.key)"
          >
            <span
              class="collection-group-arrow"
              :class="{ 'is-expanded': expandedCollectionGroups[bilibiliSpaceGroupedCollections.allCollectionsGroup.key] }"
              aria-hidden="true"
            >
              ▸
            </span>
          </button>
          <div class="collection-group-copy">
            <CollectionGroupIcon kind="collection" />
            <span class="section-label">{{ bilibiliSpaceGroupedCollections.allCollectionsGroup.title }}</span>
          </div>
          <span class="helper-text collection-group-meta">
            已选择 {{ selectedCollectionParentGroupCount(bilibiliSpaceGroupedCollections.allCollectionsGroup) }}/{{ bilibiliSpaceGroupedCollections.allCollectionsGroup.groups.length }}
            · {{ bilibiliSpaceGroupedCollections.allCollectionsGroup.groups.length }} 个集合
          </span>
          <label class="checkbox collection-group-select-all" @click.stop>
            <input
              :checked="isCollectionParentGroupSelected(bilibiliSpaceGroupedCollections.allCollectionsGroup)"
              type="checkbox"
              @change="handleCollectionParentGroupSelectAll(bilibiliSpaceGroupedCollections.allCollectionsGroup, Boolean(($event.target as HTMLInputElement | null)?.checked))"
            />
            <span>全选</span>
          </label>
        </div>
        <div
          v-if="expandedCollectionGroups[bilibiliSpaceGroupedCollections.allCollectionsGroup.key]"
          class="collection-group-list collection-group-list-nested"
        >
          <section
            v-for="group in bilibiliSpaceGroupedCollections.allCollectionsGroup.groups"
            :key="group.key"
            class="collection-group-panel collection-group-panel-nested"
          >
            <div class="collection-group-head" @click="toggleCollectionGroup(group.key)">
              <button
                type="button"
                class="collection-group-toggle"
                :aria-expanded="expandedCollectionGroups[group.key] ? 'true' : 'false'"
                @click.stop="toggleCollectionGroup(group.key)"
              >
                <span
                  class="collection-group-arrow"
                  :class="{ 'is-expanded': expandedCollectionGroups[group.key] }"
                  aria-hidden="true"
                >
                  ▸
                </span>
              </button>
              <div class="collection-group-copy">
                <CollectionGroupIcon :kind="resolveCollectionGroupIconKind(group.title)" />
                <span class="section-label">{{ group.title }}</span>
              </div>
              <span class="helper-text collection-group-meta">{{ group.entries.length }} 个视频</span>
              <label class="checkbox collection-group-select-all" @click.stop>
                <input
                  :checked="isCollectionGroupSelected(group)"
                  type="checkbox"
                  @change="handleCollectionGroupSelectAll(group, Boolean(($event.target as HTMLInputElement | null)?.checked))"
                />
                <span>全选</span>
              </label>
            </div>
            <DownloadDialogCollectionEntryList
              v-if="expandedCollectionGroups[group.key]"
              :entries="group.entries"
              :selected-collection-url-set="selectedCollectionUrlSet"
              :is-youtube-source="isYoutubeSource"
              :format-duration="formatDuration"
              :on-collection-entry-change="onCollectionEntryChange"
            />
          </section>
        </div>
      </section>

      <section
        v-if="bilibiliSpaceGroupedCollections.allSeriesGroup"
        class="collection-group-panel"
      >
        <div
          class="collection-group-head"
          @click="toggleCollectionGroup(bilibiliSpaceGroupedCollections.allSeriesGroup.key)"
        >
          <button
            type="button"
            class="collection-group-toggle"
            :aria-expanded="expandedCollectionGroups[bilibiliSpaceGroupedCollections.allSeriesGroup.key] ? 'true' : 'false'"
            @click.stop="toggleCollectionGroup(bilibiliSpaceGroupedCollections.allSeriesGroup.key)"
          >
            <span
              class="collection-group-arrow"
              :class="{ 'is-expanded': expandedCollectionGroups[bilibiliSpaceGroupedCollections.allSeriesGroup.key] }"
              aria-hidden="true"
            >
              ▸
            </span>
          </button>
          <div class="collection-group-copy">
            <CollectionGroupIcon kind="collection" />
            <span class="section-label">{{ bilibiliSpaceGroupedCollections.allSeriesGroup.title }}</span>
          </div>
          <span class="helper-text collection-group-meta">
            已选择 {{ selectedCollectionParentGroupCount(bilibiliSpaceGroupedCollections.allSeriesGroup) }}/{{ bilibiliSpaceGroupedCollections.allSeriesGroup.groups.length }}
            · {{ bilibiliSpaceGroupedCollections.allSeriesGroup.groups.length }} 个系列
          </span>
          <label class="checkbox collection-group-select-all" @click.stop>
            <input
              :checked="isCollectionParentGroupSelected(bilibiliSpaceGroupedCollections.allSeriesGroup)"
              type="checkbox"
              @change="handleCollectionParentGroupSelectAll(bilibiliSpaceGroupedCollections.allSeriesGroup, Boolean(($event.target as HTMLInputElement | null)?.checked))"
            />
            <span>全选</span>
          </label>
        </div>
        <div
          v-if="expandedCollectionGroups[bilibiliSpaceGroupedCollections.allSeriesGroup.key]"
          class="collection-group-list collection-group-list-nested"
        >
          <section
            v-for="group in bilibiliSpaceGroupedCollections.allSeriesGroup.groups"
            :key="group.key"
            class="collection-group-panel collection-group-panel-nested"
          >
            <div class="collection-group-head" @click="toggleCollectionGroup(group.key)">
              <button
                type="button"
                class="collection-group-toggle"
                :aria-expanded="expandedCollectionGroups[group.key] ? 'true' : 'false'"
                @click.stop="toggleCollectionGroup(group.key)"
              >
                <span
                  class="collection-group-arrow"
                  :class="{ 'is-expanded': expandedCollectionGroups[group.key] }"
                  aria-hidden="true"
                >
                  ▸
                </span>
              </button>
              <div class="collection-group-copy">
                <CollectionGroupIcon :kind="resolveCollectionGroupIconKind(group.title)" />
                <span class="section-label">{{ group.title }}</span>
              </div>
              <span class="helper-text collection-group-meta">{{ group.entries.length }} 个视频</span>
              <label class="checkbox collection-group-select-all" @click.stop>
                <input
                  :checked="isCollectionGroupSelected(group)"
                  type="checkbox"
                  @change="handleCollectionGroupSelectAll(group, Boolean(($event.target as HTMLInputElement | null)?.checked))"
                />
                <span>全选</span>
              </label>
            </div>
            <DownloadDialogCollectionEntryList
              v-if="expandedCollectionGroups[group.key]"
              :entries="group.entries"
              :selected-collection-url-set="selectedCollectionUrlSet"
              :is-youtube-source="isYoutubeSource"
              :format-duration="formatDuration"
              :on-collection-entry-change="onCollectionEntryChange"
            />
          </section>
        </div>
      </section>
    </div>

    <div v-else-if="showBilibiliFavoriteGroupedCollections" class="collection-group-list">
      <section
        v-for="folderGroup in bilibiliFavoriteGroupedCollections"
        :key="folderGroup.key"
        class="collection-group-panel"
      >
        <div class="collection-group-head" @click="toggleCollectionGroup(folderGroup.key)">
          <button
            type="button"
            class="collection-group-toggle"
            :aria-expanded="expandedCollectionGroups[folderGroup.key] ? 'true' : 'false'"
            @click.stop="toggleCollectionGroup(folderGroup.key)"
          >
            <span
              class="collection-group-arrow"
              :class="{ 'is-expanded': expandedCollectionGroups[folderGroup.key] }"
              aria-hidden="true"
            >
              ▸
            </span>
          </button>
          <div class="collection-group-copy">
            <CollectionGroupIcon :kind="resolveCollectionGroupIconKind(folderGroup.title)" />
            <span class="section-label">{{ folderGroup.title }}</span>
          </div>
          <span class="helper-text collection-group-meta">
            已选择
            {{
              (folderGroup.normalGroup ? selectedCollectionGroupCount(folderGroup.normalGroup) : 0)
              + selectedCollectionParentGroupCount(folderGroup.allCollectionsGroup)
              + selectedCollectionParentGroupCount(folderGroup.allSeriesGroup)
            }}
            /
            {{
              (folderGroup.normalGroup ? folderGroup.normalGroup.entries.length : 0)
              + (folderGroup.allCollectionsGroup ? folderGroup.allCollectionsGroup.groups.length : 0)
              + (folderGroup.allSeriesGroup ? folderGroup.allSeriesGroup.groups.length : 0)
            }}
          </span>
          <label class="checkbox collection-group-select-all" @click.stop>
            <input
              :checked="isFavoriteFolderSelected(folderGroup)"
              type="checkbox"
              @change="handleFavoriteFolderSelectAll(folderGroup, Boolean(($event.target as HTMLInputElement | null)?.checked))"
            />
            <span>全选</span>
          </label>
        </div>

        <div
          v-if="expandedCollectionGroups[folderGroup.key]"
          class="collection-group-list collection-group-list-nested"
        >
          <DownloadDialogCollectionEntryList
            v-if="shouldFlattenFavoriteFolderNormalGroup(folderGroup) && folderGroup.normalGroup"
            :entries="folderGroup.normalGroup.entries"
            :selected-collection-url-set="selectedCollectionUrlSet"
            :is-youtube-source="isYoutubeSource"
            :format-duration="formatDuration"
            :on-collection-entry-change="onCollectionEntryChange"
          />

          <section
            v-if="folderGroup.normalGroup && !shouldFlattenFavoriteFolderNormalGroup(folderGroup)"
            class="collection-group-panel collection-group-panel-nested"
          >
            <div class="collection-group-head" @click="toggleCollectionGroup(folderGroup.normalGroup.key)">
              <button
                type="button"
                class="collection-group-toggle"
                :aria-expanded="expandedCollectionGroups[folderGroup.normalGroup.key] ? 'true' : 'false'"
                @click.stop="toggleCollectionGroup(folderGroup.normalGroup.key)"
              >
                <span
                  class="collection-group-arrow"
                  :class="{ 'is-expanded': expandedCollectionGroups[folderGroup.normalGroup.key] }"
                  aria-hidden="true"
                >
                  ▸
                </span>
              </button>
              <div class="collection-group-copy">
                <CollectionGroupIcon kind="video" />
                <span class="section-label">{{ folderGroup.normalGroup.title }}</span>
              </div>
              <span class="helper-text collection-group-meta">{{ folderGroup.normalGroup.entries.length }} 个视频</span>
              <label class="checkbox collection-group-select-all" @click.stop>
                <input
                  :checked="isCollectionGroupSelected(folderGroup.normalGroup)"
                  type="checkbox"
                  @change="handleCollectionGroupSelectAll(folderGroup.normalGroup, Boolean(($event.target as HTMLInputElement | null)?.checked))"
                />
                <span>全选</span>
              </label>
            </div>
            <DownloadDialogCollectionEntryList
              v-if="expandedCollectionGroups[folderGroup.normalGroup.key]"
              :entries="folderGroup.normalGroup.entries"
              :selected-collection-url-set="selectedCollectionUrlSet"
              :is-youtube-source="isYoutubeSource"
              :format-duration="formatDuration"
              :on-collection-entry-change="onCollectionEntryChange"
            />
          </section>

          <section
            v-if="folderGroup.allCollectionsGroup && !shouldFlattenFavoriteFolderCollectionGroups(folderGroup)"
            class="collection-group-panel collection-group-panel-nested"
          >
            <div class="collection-group-head" @click="toggleCollectionGroup(folderGroup.allCollectionsGroup.key)">
              <button
                type="button"
                class="collection-group-toggle"
                :aria-expanded="expandedCollectionGroups[folderGroup.allCollectionsGroup.key] ? 'true' : 'false'"
                @click.stop="toggleCollectionGroup(folderGroup.allCollectionsGroup.key)"
              >
                <span
                  class="collection-group-arrow"
                  :class="{ 'is-expanded': expandedCollectionGroups[folderGroup.allCollectionsGroup.key] }"
                  aria-hidden="true"
                >
                  ▸
                </span>
              </button>
              <div class="collection-group-copy">
                <CollectionGroupIcon :kind="resolveCollectionGroupIconKind(folderGroup.allCollectionsGroup.title)" />
                <span class="section-label">{{ folderGroup.allCollectionsGroup.title }}</span>
              </div>
              <span class="helper-text collection-group-meta">
                已选择 {{ selectedCollectionParentGroupCount(folderGroup.allCollectionsGroup) }}/{{ folderGroup.allCollectionsGroup.groups.length }}
                · {{ folderGroup.allCollectionsGroup.groups.length }} {{ isBilibiliPugvSpaceSource ? "个章节" : "个合集" }}
              </span>
              <label class="checkbox collection-group-select-all" @click.stop>
                <input
                  :checked="isCollectionParentGroupSelected(folderGroup.allCollectionsGroup)"
                  type="checkbox"
                  @change="handleCollectionParentGroupSelectAll(folderGroup.allCollectionsGroup, Boolean(($event.target as HTMLInputElement | null)?.checked))"
                />
                <span>全选</span>
              </label>
            </div>
            <div
              v-if="expandedCollectionGroups[folderGroup.allCollectionsGroup.key]"
              class="collection-group-list collection-group-list-nested"
            >
              <section
                v-for="group in folderGroup.allCollectionsGroup.groups"
                :key="group.key"
                class="collection-group-panel collection-group-panel-nested"
              >
                <div class="collection-group-head" @click="toggleCollectionGroup(group.key)">
                  <button
                    type="button"
                    class="collection-group-toggle"
                    :aria-expanded="expandedCollectionGroups[group.key] ? 'true' : 'false'"
                    @click.stop="toggleCollectionGroup(group.key)"
                  >
                    <span
                      class="collection-group-arrow"
                      :class="{ 'is-expanded': expandedCollectionGroups[group.key] }"
                      aria-hidden="true"
                    >
                      ▸
                    </span>
                  </button>
                  <div class="collection-group-copy">
                    <CollectionGroupIcon :kind="resolveCollectionGroupIconKind(group.title)" />
                    <span class="section-label">{{ group.title }}</span>
                  </div>
                  <span class="helper-text collection-group-meta">{{ group.entries.length }} 个视频</span>
                  <label class="checkbox collection-group-select-all" @click.stop>
                    <input
                      :checked="isCollectionGroupSelected(group)"
                      type="checkbox"
                      @change="handleCollectionGroupSelectAll(group, Boolean(($event.target as HTMLInputElement | null)?.checked))"
                    />
                    <span>全选</span>
                  </label>
                </div>
                <DownloadDialogCollectionEntryList
                  v-if="expandedCollectionGroups[group.key]"
                  :entries="group.entries"
                  :selected-collection-url-set="selectedCollectionUrlSet"
                  :is-youtube-source="isYoutubeSource"
                  :format-duration="formatDuration"
                  :on-collection-entry-change="onCollectionEntryChange"
                />
              </section>
            </div>
          </section>

          <div
            v-if="folderGroup.allCollectionsGroup && shouldFlattenFavoriteFolderCollectionGroups(folderGroup)"
            class="collection-group-list collection-group-list-nested"
          >
            <section
              v-for="group in folderGroup.allCollectionsGroup.groups"
              :key="group.key"
              class="collection-group-panel collection-group-panel-nested"
            >
              <div class="collection-group-head" @click="toggleCollectionGroup(group.key)">
                <button
                  type="button"
                  class="collection-group-toggle"
                  :aria-expanded="expandedCollectionGroups[group.key] ? 'true' : 'false'"
                  @click.stop="toggleCollectionGroup(group.key)"
                >
                  <span
                    class="collection-group-arrow"
                    :class="{ 'is-expanded': expandedCollectionGroups[group.key] }"
                    aria-hidden="true"
                  >
                    ▸
                  </span>
                </button>
                <div class="collection-group-copy">
                  <CollectionGroupIcon :kind="resolveCollectionGroupIconKind(group.title)" />
                  <span class="section-label">{{ group.title }}</span>
                </div>
                <span class="helper-text collection-group-meta">{{ group.entries.length }} 个视频</span>
                <label class="checkbox collection-group-select-all" @click.stop>
                  <input
                    :checked="isCollectionGroupSelected(group)"
                    type="checkbox"
                    @change="handleCollectionGroupSelectAll(group, Boolean(($event.target as HTMLInputElement | null)?.checked))"
                  />
                  <span>全选</span>
                </label>
              </div>
              <DownloadDialogCollectionEntryList
                v-if="expandedCollectionGroups[group.key]"
                :entries="group.entries"
                :selected-collection-url-set="selectedCollectionUrlSet"
                :is-youtube-source="isYoutubeSource"
                :format-duration="formatDuration"
                :on-collection-entry-change="onCollectionEntryChange"
              />
            </section>
          </div>

          <section
            v-if="folderGroup.allSeriesGroup"
            class="collection-group-panel collection-group-panel-nested"
          >
            <div class="collection-group-head" @click="toggleCollectionGroup(folderGroup.allSeriesGroup.key)">
              <button
                type="button"
                class="collection-group-toggle"
                :aria-expanded="expandedCollectionGroups[folderGroup.allSeriesGroup.key] ? 'true' : 'false'"
                @click.stop="toggleCollectionGroup(folderGroup.allSeriesGroup.key)"
              >
                <span
                  class="collection-group-arrow"
                  :class="{ 'is-expanded': expandedCollectionGroups[folderGroup.allSeriesGroup.key] }"
                  aria-hidden="true"
                >
                  ▸
                </span>
              </button>
              <div class="collection-group-copy">
                <CollectionGroupIcon kind="collection" />
                <span class="section-label">{{ folderGroup.allSeriesGroup.title }}</span>
              </div>
              <span class="helper-text collection-group-meta">
                已选择 {{ selectedCollectionParentGroupCount(folderGroup.allSeriesGroup) }}/{{ folderGroup.allSeriesGroup.groups.length }}
                · {{ folderGroup.allSeriesGroup.groups.length }} 个系列
              </span>
              <label class="checkbox collection-group-select-all" @click.stop>
                <input
                  :checked="isCollectionParentGroupSelected(folderGroup.allSeriesGroup)"
                  type="checkbox"
                  @change="handleCollectionParentGroupSelectAll(folderGroup.allSeriesGroup, Boolean(($event.target as HTMLInputElement | null)?.checked))"
                />
                <span>全选</span>
              </label>
            </div>
            <div
              v-if="expandedCollectionGroups[folderGroup.allSeriesGroup.key]"
              class="collection-group-list collection-group-list-nested"
            >
              <section
                v-for="group in folderGroup.allSeriesGroup.groups"
                :key="group.key"
                class="collection-group-panel collection-group-panel-nested"
              >
                <div class="collection-group-head" @click="toggleCollectionGroup(group.key)">
                  <button
                    type="button"
                    class="collection-group-toggle"
                    :aria-expanded="expandedCollectionGroups[group.key] ? 'true' : 'false'"
                    @click.stop="toggleCollectionGroup(group.key)"
                  >
                    <span
                      class="collection-group-arrow"
                      :class="{ 'is-expanded': expandedCollectionGroups[group.key] }"
                      aria-hidden="true"
                    >
                      ▸
                    </span>
                  </button>
                  <div class="collection-group-copy">
                    <CollectionGroupIcon :kind="resolveCollectionGroupIconKind(group.title)" />
                    <span class="section-label">{{ group.title }}</span>
                  </div>
                  <span class="helper-text collection-group-meta">{{ group.entries.length }} 个视频</span>
                  <label class="checkbox collection-group-select-all" @click.stop>
                    <input
                      :checked="isCollectionGroupSelected(group)"
                      type="checkbox"
                      @change="handleCollectionGroupSelectAll(group, Boolean(($event.target as HTMLInputElement | null)?.checked))"
                    />
                    <span>全选</span>
                  </label>
                </div>
                <DownloadDialogCollectionEntryList
                  v-if="expandedCollectionGroups[group.key]"
                  :entries="group.entries"
                  :selected-collection-url-set="selectedCollectionUrlSet"
                  :is-youtube-source="isYoutubeSource"
                  :format-duration="formatDuration"
                  :on-collection-entry-change="onCollectionEntryChange"
                />
              </section>
            </div>
          </section>
        </div>
      </section>
    </div>

    <div v-else-if="showYoutubeChannelGroupedCollections" class="collection-group-list">
      <section
        v-for="group in youtubeChannelGroupedCollections.normalGroups"
        :key="group.key"
        class="collection-group-panel"
      >
        <div class="collection-group-head" @click="toggleCollectionGroup(group.key)">
          <button
            type="button"
            class="collection-group-toggle"
            :aria-expanded="expandedCollectionGroups[group.key] ? 'true' : 'false'"
            @click.stop="toggleCollectionGroup(group.key)"
          >
            <span
              class="collection-group-arrow"
              :class="{ 'is-expanded': expandedCollectionGroups[group.key] }"
              aria-hidden="true"
            >
              ▸
            </span>
          </button>
          <div class="collection-group-copy">
            <CollectionGroupIcon :kind="resolveCollectionGroupIconKind(group.title)" />
            <span class="section-label">{{ group.title }}</span>
          </div>
          <span class="helper-text collection-group-meta">{{ group.entries.length }} 个视频</span>
          <label class="checkbox collection-group-select-all" @click.stop>
            <input
              :checked="isCollectionGroupSelected(group)"
              type="checkbox"
              @change="handleCollectionGroupSelectAll(group, Boolean(($event.target as HTMLInputElement | null)?.checked))"
            />
            <span>全选</span>
          </label>
        </div>
        <DownloadDialogCollectionEntryList
          v-if="expandedCollectionGroups[group.key]"
          :entries="group.entries"
          :selected-collection-url-set="selectedCollectionUrlSet"
          :is-youtube-source="isYoutubeSource"
          :format-duration="formatDuration"
          :on-collection-entry-change="onCollectionEntryChange"
        />
      </section>

      <section
        v-if="youtubeChannelGroupedCollections.allPlaylistsGroup"
        class="collection-group-panel"
      >
        <div
          class="collection-group-head"
          @click="toggleCollectionGroup(youtubeChannelGroupedCollections.allPlaylistsGroup.key)"
        >
          <button
            type="button"
            class="collection-group-toggle"
            :aria-expanded="expandedCollectionGroups[youtubeChannelGroupedCollections.allPlaylistsGroup.key] ? 'true' : 'false'"
            @click.stop="toggleCollectionGroup(youtubeChannelGroupedCollections.allPlaylistsGroup.key)"
          >
            <span
              class="collection-group-arrow"
              :class="{ 'is-expanded': expandedCollectionGroups[youtubeChannelGroupedCollections.allPlaylistsGroup.key] }"
              aria-hidden="true"
            >
              ▸
            </span>
          </button>
          <div class="collection-group-copy">
            <CollectionGroupIcon kind="yt-playlist" />
            <span class="section-label">{{ youtubeChannelGroupedCollections.allPlaylistsGroup.title }}</span>
          </div>
          <span class="helper-text collection-group-meta">
            已选择 {{ selectedCollectionParentGroupCount(youtubeChannelGroupedCollections.allPlaylistsGroup) }}/{{ youtubeChannelGroupedCollections.allPlaylistsGroup.groups.length }}
            · {{ youtubeChannelGroupedCollections.allPlaylistsGroup.groups.length }} 个播放列表
          </span>
          <label class="checkbox collection-group-select-all" @click.stop>
            <input
              :checked="isCollectionParentGroupSelected(youtubeChannelGroupedCollections.allPlaylistsGroup)"
              type="checkbox"
              @change="handleCollectionParentGroupSelectAll(youtubeChannelGroupedCollections.allPlaylistsGroup, Boolean(($event.target as HTMLInputElement | null)?.checked))"
            />
            <span>全选</span>
          </label>
        </div>
        <div
          v-if="expandedCollectionGroups[youtubeChannelGroupedCollections.allPlaylistsGroup.key]"
          class="collection-group-list collection-group-list-nested"
        >
          <section
            v-for="group in youtubeChannelGroupedCollections.allPlaylistsGroup.groups"
            :key="group.key"
            class="collection-group-panel collection-group-panel-nested"
          >
            <div class="collection-group-head" @click="toggleCollectionGroup(group.key)">
              <button
                type="button"
                class="collection-group-toggle"
                :aria-expanded="expandedCollectionGroups[group.key] ? 'true' : 'false'"
                @click.stop="toggleCollectionGroup(group.key)"
              >
                <span
                  class="collection-group-arrow"
                  :class="{ 'is-expanded': expandedCollectionGroups[group.key] }"
                  aria-hidden="true"
                >
                  ▸
                </span>
              </button>
              <div class="collection-group-copy">
                <CollectionGroupIcon :kind="resolveCollectionGroupIconKind(group.title)" />
                <span class="section-label">{{ group.title }}</span>
              </div>
              <span class="helper-text collection-group-meta">{{ group.entries.length }} 个视频</span>
              <label class="checkbox collection-group-select-all" @click.stop>
                <input
                  :checked="isCollectionGroupSelected(group)"
                  type="checkbox"
                  @change="handleCollectionGroupSelectAll(group, Boolean(($event.target as HTMLInputElement | null)?.checked))"
                />
                <span>全选</span>
              </label>
            </div>
            <DownloadDialogCollectionEntryList
              v-if="expandedCollectionGroups[group.key]"
              :entries="group.entries"
              :selected-collection-url-set="selectedCollectionUrlSet"
              :is-youtube-source="isYoutubeSource"
              :format-duration="formatDuration"
              :on-collection-entry-change="onCollectionEntryChange"
            />
          </section>
        </div>
      </section>
    </div>

    <div v-else-if="showGroupedCollectionEntries" class="collection-group-list">
      <section
        v-for="group in groupedCollectionEntries"
        :key="group.key"
        class="collection-group-panel"
      >
        <div class="collection-group-head" @click="toggleCollectionGroup(group.key)">
          <button
            type="button"
            class="collection-group-toggle"
            :aria-expanded="expandedCollectionGroups[group.key] ? 'true' : 'false'"
            @click.stop="toggleCollectionGroup(group.key)"
          >
            <span
              class="collection-group-arrow"
              :class="{ 'is-expanded': expandedCollectionGroups[group.key] }"
              aria-hidden="true"
            >
              ▸
            </span>
          </button>
          <div class="collection-group-copy">
            <CollectionGroupIcon :kind="resolveCollectionGroupIconKind(group.title)" />
            <span class="section-label">{{ group.title }}</span>
          </div>
          <span class="helper-text collection-group-meta">{{ group.entries.length }} 个视频</span>
          <label class="checkbox collection-group-select-all" @click.stop>
            <input
              :checked="isCollectionGroupSelected(group)"
              type="checkbox"
              @change="handleCollectionGroupSelectAll(group, Boolean(($event.target as HTMLInputElement | null)?.checked))"
            />
            <span>全选</span>
          </label>
        </div>
        <DownloadDialogCollectionEntryList
          v-if="expandedCollectionGroups[group.key]"
          :entries="group.entries"
          :selected-collection-url-set="selectedCollectionUrlSet"
          :is-youtube-source="isYoutubeSource"
          :format-duration="formatDuration"
          :on-collection-entry-change="onCollectionEntryChange"
        />
      </section>
    </div>

    <DownloadDialogCollectionEntryList
      v-else-if="hasCollectionEntries"
      :entries="collectionEntries"
      :selected-collection-url-set="selectedCollectionUrlSet"
      :is-youtube-source="isYoutubeSource"
      :format-duration="formatDuration"
      :on-collection-entry-change="onCollectionEntryChange"
    />

    <p
      v-else-if="!parsingCollection && !collectionParseError"
      class="helper-text"
    >
      暂未获取到合集条目。
    </p>

    <div v-if="parsingCollection" class="helper-text collection-loading">
      <span class="loading-spinner" aria-hidden="true"></span>
      <span>{{ collectionProgressSummary }}</span>
    </div>
    <p v-else-if="collectionParseError" class="helper-text">{{ collectionParseError }}</p>
  </section>
</template>

<style scoped src="./DownloadDialog.css"></style>
