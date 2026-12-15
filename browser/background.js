// Nortex Cat: передаёт котику, что нейросеть на вкладке пишет или закончила,
// что играет на музыкальных сайтах, и передаёт вкладке просьбы котика с плашки плеера.
// Связь — native messaging: браузер сам запускает котика (claudecat.exe),
// без открытых портов и интернета.

const HOST = "com.nortexlabs.cat";
let port = null;

function connect() {
  if (port) return port;
  try {
    port = chrome.runtime.connectNative(HOST);
    port.onDisconnect.addListener(() => {
      port = null;
    });
    // котик просит вкладку с музыкой: перемотать, громкость, «Нравится»
    port.onMessage.addListener((m) => {
      if (!m || m.kind !== "cmd" || !m.tab) return;
      try {
        const r = chrome.tabs.sendMessage(m.tab, m);
        if (r && r.catch) r.catch(() => {});
      } catch (e) {
        // вкладку закрыли
      }
    });
    port.postMessage({ kind: "hello", browser: browserName() });
  } catch (e) {
    port = null;
  }
  return port;
}

function browserName() {
  const ua = navigator.userAgent;
  if (/Firefox\//.test(ua)) return "firefox";
  if (/Edg\//.test(ua)) return "edge";
  if (/YaBrowser\//.test(ua)) return "yandex";
  return "chrome";
}

function send(msg) {
  const p = connect();
  if (!p) return;
  try {
    p.postMessage(msg);
  } catch (e) {
    port = null;
  }
}

chrome.runtime.onMessage.addListener((msg, sender) => {
  if (msg && msg.kind === "music" && sender.tab) {
    send({ ...msg, tab: sender.tab.id, browser: browserName() });
    return;
  }
  if (!msg || msg.kind !== "state" || !sender.tab) return;
  send({
    kind: "state",
    site: msg.site,
    generating: !!msg.generating,
    title: msg.title || "",
    tab: sender.tab.id,
    browser: browserName(),
  });
});

chrome.tabs.onRemoved.addListener((tab) => {
  send({ kind: "closed", tab, browser: browserName() });
});

connect();
