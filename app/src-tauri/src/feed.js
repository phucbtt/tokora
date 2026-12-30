// Finds the neighbouring item of TikTok's feed, and moves on by itself when a
// video has played through, if the user turned that on. Calls no IPC and reads
// no page data.
(() => {
  if (window.__tokoraFeed) return;

  // The feed item: the closest ancestor with a neighbour of about its size that
  // lies past it. A layer drawn over the video is not a neighbour.
  const beside = (video, forward) => {
    const other = (el) => (forward ? el.nextElementSibling : el.previousElementSibling);
    const follows = (el) => {
      const next = other(el);
      if (!next) return false;
      const a = el.getBoundingClientRect();
      const b = next.getBoundingClientRect();
      return b.height >= a.height * 0.8 && (forward ? b.top >= a.bottom - 2 : b.bottom <= a.top + 2);
    };
    const path = [];
    let item = video;
    while (item && item !== document.body && !follows(item)) {
      path.push(`${item.tagName}:${item.offsetHeight}`);
      item = item.parentElement;
    }
    const found = item && item !== document.body;
    return { item: found ? item : null, target: found ? other(item) : null, path };
  };

  // The key the site itself listens to, for a layout without a feed item.
  const arrow = (forward) => {
    const key = forward ? "ArrowDown" : "ArrowUp";
    const event = { key, code: key, keyCode: forward ? 40 : 38, bubbles: true };
    document.body.dispatchEvent(new KeyboardEvent("keydown", event));
  };

  // Only the video being watched counts, not a preview beside it.
  const watched = (video) => {
    const small = document.pictureInPictureElement;
    if (small) return video === small;
    const box = video.getBoundingClientRect();
    const width = Math.min(box.right, innerWidth) - Math.max(box.left, 0);
    const height = Math.min(box.bottom, innerHeight) - Math.max(box.top, 0);
    return Math.max(width, 0) * Math.max(height, 0) >= innerWidth * innerHeight * 0.25;
  };

  let moved = 0;
  const finished = (video) => {
    if (!feed.autoNext || !watched(video) || Date.now() - moved < 1500) return;
    moved = Date.now();
    if (document.pictureInPictureElement && window.__tokoraPip) {
      window.__tokoraPip.step(true);
      return;
    }
    const { target } = beside(video, true);
    if (target) target.scrollIntoView({ block: "start", behavior: "smooth" });
    else arrow(true);
  };

  const last = new WeakMap();
  const onTime = ({ target: video }) => {
    if (!(video instanceof HTMLVideoElement)) return;
    const before = last.get(video);
    const now = video.currentTime;
    last.set(video, now);
    // TikTok loops its videos, so the end shows as a jump back to the start.
    const length = video.duration;
    if (!Number.isFinite(length) || video.paused) return;
    if (before > length - 1 && now < before && now < 1) finished(video);
  };

  const feed = { autoNext: false, beside, arrow };
  window.__tokoraFeed = feed;
  document.addEventListener("timeupdate", onTime, true);
  document.addEventListener("ended", ({ target }) => target instanceof HTMLVideoElement && finished(target), true);
})();
