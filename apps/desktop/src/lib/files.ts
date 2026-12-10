const UNITS = ["B", "KB", "MB", "GB"];

/** "3.4 MB". Uses 1024 steps, as file managers do. */
export function fileSize(bytes: number): string {
  let n = bytes;
  let u = 0;
  while (n >= 1024 && u < UNITS.length - 1) {
    n /= 1024;
    u++;
  }
  return `${u === 0 || n >= 10 ? Math.round(n) : n.toFixed(1)} ${UNITS[u]}`;
}

/** Pictures the webview is allowed to show (the server vouches for these). */
export function isShownImage(a: { content_type: string; width: number | null; height: number | null }): boolean {
  return /^image\/(png|jpeg|webp|gif)$/.test(a.content_type) && !!a.width && !!a.height;
}
