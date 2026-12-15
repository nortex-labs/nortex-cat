// Nortex Cat: подсказывает плееру котика, что играет на музыкальном сайте.
// Берёт то же, что сайт сам показывает Windows (navigator.mediaSession):
// название, исполнителя, альбом, обложку и играет ли. Больше ничего со
// страницы не читается.

(() => {
  let last = "";
  let lastAt = 0;

  function mediaPlaying() {
    for (const el of document.querySelectorAll("audio, video")) {
      if (!el.paused && !el.ended && el.readyState > 2 && !el.muted) return true;
    }
    return false;
  }

  function art(md) {
    const list = (md && md.artwork) || [];
    if (!list.length) return "";
    // самая крупная картинка
    let best = list[0];
    let bestW = 0;
    for (const a of list) {
      const w = parseInt(String(a.sizes || "0").split("x")[0], 10) || 0;
      if (w >= bestW) {
        best = a;
        bestW = w;
      }
    }
    try {
      return new URL(best.src, location.href).href;
    } catch (e) {
      return "";
    }
  }

  function check() {
    const ms = navigator.mediaSession;
    const md = ms && ms.metadata;
    const state = ms ? ms.playbackState : "none";
    const playing = state === "playing" || (state !== "paused" && mediaPlaying());
    const title = ((md && md.title) || "").trim();
    if (!title) return;
    const msg = {
      kind: "music",
      t: title.slice(0, 200),
      a: ((md && md.artist) || "").slice(0, 200),
      al: ((md && md.album) || "").slice(0, 200),
      art: art(md).slice(0, 1000),
      pl: playing,
      site: location.hostname,
    };
    const sig = JSON.stringify(msg);
    const now = Date.now();
    // изменилось — сразу; играет — напоминаем раз в 5 секунд
    if (sig === last && (!playing || now - lastAt < 5000)) return;
    last = sig;
    lastAt = now;
    try {
      chrome.runtime.sendMessage(msg);
    } catch (e) {
      // расширение обновили — вкладка больше не связана с ним
    }
  }

  for (const ev of ["play", "pause", "ended", "loadedmetadata"]) {
    document.addEventListener(ev, () => setTimeout(check, 200), true);
  }
  setInterval(check, 1500);
  check();
})();
