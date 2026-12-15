// Nortex Cat: подсказывает плееру котика, что играет на музыкальном сайте.
// Берёт то же, что сайт сам показывает Windows (navigator.mediaSession):
// название, исполнителя, альбом, обложку и играет ли; со звучащего <audio>/<video> —
// время и громкость; кнопку «Нравится» в плеере сайта — есть ли и нажата ли.
// По просьбе котика (с его плашки) мотает песню, меняет громкость на сайте
// и жмёт «Нравится». Больше ничего со страницы не читается и не трогается.

(() => {
  let last = "";
  let lastAt = 0;
  let lastPos = -1;

  // главный звук страницы: тот, что играет, иначе самый длинный
  function media() {
    let best = null;
    for (const el of document.querySelectorAll("audio, video")) {
      if (!el.paused && !el.ended && el.readyState > 2 && !el.muted) return el;
      if (!best || (el.duration || 0) > (best.duration || 0)) best = el;
    }
    return best;
  }

  function mediaPlaying() {
    for (const el of document.querySelectorAll("audio, video")) {
      if (!el.paused && !el.ended && el.readyState > 2 && !el.muted) return true;
    }
    return false;
  }

  // «Нравится» в плеере сайта: по подписи кнопки, не «Не нравится»
  const LIKE = /(^|[^а-яё])нравится|понравилось|\blike\b|liked songs|любимые|в коллекцию|из коллекции|в мою музыку|из моей музыки/i;
  // «Мне нравится» содержит «не нравится» — поэтому «не» только отдельным словом
  const UNLIKE = /dislike|(^|[^а-яё])не (нравится|понравилось)/i;
  const NOW_ON = /remove from|удалить из|убрать из|^liked$|unlike|больше не нравится/i;

  function likeButton() {
    const list = [...document.querySelectorAll("button, [role=button]")].filter((b) => {
      const name = (b.getAttribute("aria-label") || b.getAttribute("title") || "").trim();
      return name && LIKE.test(name) && !UNLIKE.test(name) && b.offsetParent !== null;
    });
    if (!list.length) return null;
    // кнопка в нижней панели плеера важнее кнопок в списке песен
    const inBar = list.find((b) => b.closest("ytmusic-player-bar, footer, [class*=player-bar], [class*=PlayerBar], [class*=playerBar], [class*=player_controls], [class*=playControls], [data-testid=now-playing-widget], [class*=Player]"));
    return inBar || list[0];
  }

  function liked(b) {
    if (!b) return null;
    const name = (b.getAttribute("aria-label") || b.getAttribute("title") || "").trim();
    if (b.getAttribute("aria-pressed") === "true" || b.getAttribute("aria-checked") === "true") return true;
    if (NOW_ON.test(name)) return true;
    if (b.getAttribute("aria-pressed") === "false" || b.getAttribute("aria-checked") === "false") return false;
    return /(^|[\s_-])(active|selected|liked|is-liked|sc-button-selected|checked)([\s_-]|$)/i.test(String(b.className || ""));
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

  function check(force) {
    const ms = navigator.mediaSession;
    const md = ms && ms.metadata;
    const state = ms ? ms.playbackState : "none";
    const playing = state === "playing" || (state !== "paused" && mediaPlaying());
    const title = ((md && md.title) || "").trim();
    if (!title) return;
    const el = media();
    const lb = likeButton();
    const msg = {
      kind: "music",
      t: title.slice(0, 200),
      a: ((md && md.artist) || "").slice(0, 200),
      al: ((md && md.album) || "").slice(0, 200),
      art: art(md).slice(0, 1000),
      pl: playing,
      site: location.hostname,
    };
    if (el && isFinite(el.duration) && el.duration > 0) {
      msg.d = el.duration;
    }
    if (el) msg.v = el.volume;
    if (lb) msg.lk = liked(lb);
    const sig = JSON.stringify(msg);
    const pos = el ? el.currentTime : 0;
    const now = Date.now();
    // перемотали на сайте — позиция ушла от ожидаемой
    const expected = lastPos + (playing ? (now - lastAt) / 1000 : 0);
    const jumped = lastPos >= 0 && Math.abs(pos - expected) > 3;
    // изменилось — сразу; играет — напоминаем раз в 5 секунд
    if (!force && !jumped && sig === last && (!playing || now - lastAt < 5000)) return;
    last = sig;
    lastAt = now;
    lastPos = pos;
    if (msg.d) msg.p = pos;
    try {
      chrome.runtime.sendMessage(msg);
    } catch (e) {
      // расширение обновили — вкладка больше не связана с ним
    }
  }

  // просьбы котика с плашки
  chrome.runtime.onMessage.addListener((m) => {
    if (!m || m.kind !== "cmd") return;
    const el = media();
    if (m.cmd === "seek" && el && isFinite(el.duration)) {
      el.currentTime = Math.max(0, Math.min(el.duration - 0.5, Number(m.v) || 0));
    } else if (m.cmd === "vol" && el) {
      el.volume = Math.max(0, Math.min(1, Number(m.v) || 0));
      if (el.volume > 0 && el.muted) el.muted = false;
    } else if (m.cmd === "like") {
      const b = likeButton();
      if (b) b.click();
    }
    setTimeout(() => check(true), 400);
  });

  for (const ev of ["play", "pause", "ended", "loadedmetadata", "seeked", "volumechange"]) {
    document.addEventListener(ev, () => setTimeout(check, 200), true);
  }
  setInterval(check, 1500);
  check();
})();
