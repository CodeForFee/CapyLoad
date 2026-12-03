// The browser's own language files, but with a language the user can choose.
// Shared by the popup (as a script) and the service worker (importScripts).
let words = {};
async function loadWords(lang) {
  const l = lang ?? (chrome.i18n.getUILanguage().startsWith('vi') ? 'vi' : 'en');
  words = await (await fetch(chrome.runtime.getURL(`_locales/${l}/messages.json`))).json();
  return l;
}
const tr = (k) => words[k]?.message ?? k;
