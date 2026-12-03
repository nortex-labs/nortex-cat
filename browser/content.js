// Nortex Cat: смотрит, пишет ли нейросеть ответ на этой вкладке.
// Признак — кнопка «Стоп» у поля ввода: она есть, только пока идёт ответ.
// Текст переписки никуда не уходит: котику — только «пишет / закончил»,
// название сайта и заголовок вкладки.

(() => {
  const SITES = {
    "chatgpt.com": "chatgpt",
    "claude.ai": "claude",
    "gemini.google.com": "gemini",
  };
  const site = SITES[location.hostname];
  if (!site) return;

  // Кнопки «Стоп» у каждого сайта; запасной вариант — подпись со словом stop/остановить.
  const EXACT = [
    'button[data-testid="stop-button"]', // ChatGPT
    'button[aria-label="Stop response"]', // Claude, Gemini
    'button[aria-label="Stop streaming"]',
    'button.stop', // Gemini
  ];
  const WORDS = /^(stop|остановить|прервать|стоп)\b/i;

  function visible(el) {
    if (!el || el.disabled) return false;
    const r = el.getBoundingClientRect();
    return r.width > 0 && r.height > 0;
  }

  function generating() {
    for (const sel of EXACT) {
      for (const el of document.querySelectorAll(sel)) if (visible(el)) return true;
    }
    for (const el of document.querySelectorAll("button[aria-label]")) {
      if (WORDS.test(el.getAttribute("aria-label").trim()) && visible(el)) return true;
    }
    return false;
  }

  function title() {
    const t = document.title.replace(/\s*[-|–]\s*(ChatGPT|Claude|Gemini).*$/i, "").trim();
    return t && !/^(ChatGPT|Claude|Gemini)$/i.test(t) ? t.slice(0, 60) : "";
  }

  // сначала «не пишет»: открытие вкладки не считается концом ответа
  let last = false;
  let timer = null;
  function check() {
    timer = null;
    const now = generating();
    if (now === last) return;
    last = now;
    try {
      chrome.runtime.sendMessage({ kind: "state", site, generating: now, title: title() });
    } catch (e) {
      // расширение обновили — эта вкладка больше не связана с ним
    }
  }
  // кнопка появляется и исчезает без перезагрузки страницы
  new MutationObserver(() => {
    if (!timer) timer = setTimeout(check, 300);
  }).observe(document.documentElement, { childList: true, subtree: true, attributes: true, attributeFilter: ["aria-label", "disabled", "class"] });
  setInterval(check, 2000);
  check();
})();
