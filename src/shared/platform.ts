/**
 * 检测当前前端是否运行在 macOS 平台。
 */
export function isMacOS(): boolean {
  if (typeof navigator === "undefined") {
    return false;
  }
  const platform = navigator.platform || "";
  const userAgent = navigator.userAgent || "";
  return /Mac/i.test(platform) || /Macintosh|Mac OS X/i.test(userAgent);
}
