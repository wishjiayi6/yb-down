declare module "*.png" {
  const src: string;
  export default src;
}
declare module "*.ico" {
  const src: string;
  export default src;
}
declare module "*.svg" {
  const src: string;
  export default src;
}
declare module "*CollectionGroupIcon.vue" {
  import type { DefineComponent } from "vue";
  export type CollectionGroupIconKind =
    | "home"
    | "video"
    | "collection"
    | "series"
    | "favorite"
    | "bangumi"
    | "course"
    | "shorts"
    | "yt-video"
    | "yt-playlist";
  const component: DefineComponent<Record<string, unknown>, Record<string, unknown>, unknown>;
  export default component;
}
declare module "*.vue" {
  import type { DefineComponent } from "vue";
  const component: DefineComponent<Record<string, unknown>, Record<string, unknown>, unknown>;
  export default component;
}
