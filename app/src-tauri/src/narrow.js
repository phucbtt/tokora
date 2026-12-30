// Narrow windows only: hide TikTok's left icon column so the video gets the full
// width, as on a phone. The column is found by shape, not by class name.
(() => {
  if (!/(^|\.)tiktok\.com$/.test(location.hostname)) return;
  const NARROW = 700; // CSS px; standard mode is never this narrow
  const hidden = new Set();
  let observer = null;
  let pending = 0;

  const isColumn = (el) => {
    const box = el.getBoundingClientRect();
    return box.left <= 4 && box.width >= 40 && box.width <= 260 && box.height >= innerHeight * 0.7;
  };

  const hide = () => {
    pending = 0;
    // Nothing to do while a column we hid is still in the page and still hidden.
    for (const el of hidden) {
      if (el.isConnected && el.style.display === "none") return;
      hidden.delete(el);
    }
    // Outermost column-shaped ancestor of whatever sits at the left edge.
    let column = null;
    for (let el = document.elementFromPoint(8, innerHeight / 2); el && el !== document.body; el = el.parentElement) {
      if (isColumn(el)) column = el;
    }
    if (column) {
      column.style.setProperty("display", "none", "important");
      hidden.add(column);
    }
  };

  // At most one check per 500 ms, and only after the page actually changed.
  const schedule = () => {
    pending ||= setTimeout(hide, 500);
  };

  // The page is a single-page app, so watch it, but only while narrow.
  const apply = () => {
    if (innerWidth <= NARROW) {
      if (!observer) {
        observer = new MutationObserver(schedule);
        observer.observe(document.documentElement, { childList: true, subtree: true });
      }
      schedule();
    } else {
      observer?.disconnect();
      observer = null;
      clearTimeout(pending);
      pending = 0;
      for (const el of hidden) el.style.removeProperty("display");
      hidden.clear();
    }
  };

  addEventListener("resize", apply);
  // This script runs before the document is built.
  addEventListener("DOMContentLoaded", apply);
})();
