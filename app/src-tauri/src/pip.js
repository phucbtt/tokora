// Toggles Picture-in-Picture for the video being watched. Evaluated on demand
// with a user gesture; reads no page data and calls no IPC.
(async () => {
  if (document.pictureInPictureElement) {
    await document.exitPictureInPicture();
    return "closed";
  }

  const area = (video) => {
    const box = video.getBoundingClientRect();
    const width = Math.min(box.right, innerWidth) - Math.max(box.left, 0);
    const height = Math.min(box.bottom, innerHeight) - Math.max(box.top, 0);
    return Math.max(width, 0) * Math.max(height, 0);
  };
  // A playing video beats a paused one; then the most visible wins.
  const video = [...document.querySelectorAll("video")]
    .filter((v) => v.readyState > 0 && area(v) > 0)
    .sort((a, b) => a.paused - b.paused || area(b) - area(a))[0];
  if (!video) return "no video";

  // The feed moves to another <video> element: move the small window with it.
  // Allowed without a gesture while Picture-in-Picture is already open.
  if (!window.__tokoraPip) {
    const show = (next) => {
      next.disablePictureInPicture = false;
      return next.requestPictureInPicture().catch(() => {});
    };

    // The small window gets no scroll events, so its buttons and the wheel move
    // the feed by one item instead. Returns what happened, for the app's log:
    // tag names and sizes only, never page content.
    const step = async (forward) => {
      const current = document.pictureInPictureElement;
      if (!current) return "closed";
      const source = current.currentSrc;
      const { item, target, path } = window.__tokoraFeed.beside(current, forward);
      const state = `${forward ? "next" : "previous"} ${document.visibilityState}`;
      if (!item) {
        window.__tokoraFeed.arrow(forward);
        return `${state}: no feed item, sent arrow key; ${path.join(" ")}`;
      }
      const found = `item ${item.tagName}:${item.offsetHeight}`;
      target.scrollIntoView({ block: "start" });

      // Normally the page starts the new video and the listener below follows.
      // A minimized page may not notice the scroll, so start it here if needed.
      for (let tries = 0; tries < 10; tries++) {
        await new Promise((done) => setTimeout(done, 300));
        const now = document.pictureInPictureElement;
        if (now !== current || current.currentSrc !== source) return `${state}: page moved; ${found}`;
        const next = target.querySelector("video");
        if (!next || next.readyState === 0) continue;
        current.pause();
        await next.play().catch(() => {});
        await show(next);
        return `${state}: started here; ${found}`;
      }
      return `${state}: no video in the next item; ${found}`;
    };
    const controls = () => {
      const press = (forward) => async () => {
        window.__tokoraPip.last = await step(forward);
      };
      navigator.mediaSession.setActionHandler("previoustrack", press(false));
      navigator.mediaSession.setActionHandler("nexttrack", press(true));
    };
    const report = () => {
      controls();
      const { last } = window.__tokoraPip;
      window.__tokoraPip.last = null;
      return last && `button ${last}`;
    };
    window.__tokoraPip = { controls, step, report };

    document.addEventListener(
      "playing",
      ({ target }) => {
        if (!(target instanceof HTMLVideoElement)) return;
        // Wait for the feed to stop the previous video, so that a second video
        // playing beside the watched one does not take the window over.
        setTimeout(() => {
          const current = document.pictureInPictureElement;
          if (!current || target.paused) return;
          controls(); // the page may have replaced them for the new video
          if (current === target) return;
          if (current.isConnected && !current.paused) return;
          show(target);
        }, 200);
      },
      true,
    );
  }

  window.__tokoraPip.controls();

  video.disablePictureInPicture = false;
  await video.requestPictureInPicture();
  return "opened";
})();
