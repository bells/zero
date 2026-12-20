// Host-owned chrome for a pinned capture. The page can load only its own
// image; closing is the single application command it may invoke.
const zh = navigator.language.startsWith("zh");
document.documentElement.lang = zh ? "zh-CN" : "en";
const title = zh ? "钉图" : "Pin";
document.title = title;
document.getElementById("pin-title").textContent = title;
const close = document.getElementById("pin-close");
close.setAttribute("aria-label", zh ? "关闭钉图" : "Close pinned image");
document.getElementById("pin-image").alt = zh ? "已钉住的截图" : "Pinned screenshot";

function closePin() {
  void window.__TAURI_INTERNALS__.invoke("plugin_pin_close").catch(() => undefined);
}

close.addEventListener("click", closePin);
window.addEventListener("keydown", (event) => {
  if (event.key === "Escape") closePin();
});
