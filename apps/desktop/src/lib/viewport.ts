// Keeps the app exactly as tall as what's visible when the on-screen keyboard
// opens. Some Android WebViews leave the layout viewport full height and just
// scroll the page to reveal the focused field, which pushes the header and
// messages off the top. Instead the root is pinned to the visual viewport and
// the page is never allowed to scroll.

export function trackViewport(): void {
  const vv = window.visualViewport;
  if (!vv) return;
  const root = document.documentElement;
  const apply = () => {
    root.style.setProperty("--app-h", `${Math.round(vv.height)}px`);
    // Taller than the visible area by more than a nav bar means the keyboard is up.
    root.classList.toggle("keyboard-open", window.screen.height - vv.height > 200 && vv.height < window.innerHeight + 1);
    if (window.scrollY !== 0 || vv.offsetTop !== 0) window.scrollTo(0, 0);
    if (document.scrollingElement && document.scrollingElement.scrollTop !== 0) document.scrollingElement.scrollTop = 0;
  };
  vv.addEventListener("resize", apply);
  vv.addEventListener("scroll", apply);
  window.addEventListener("scroll", apply, { passive: true });
  apply();
}
