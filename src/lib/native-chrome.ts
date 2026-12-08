import { getCurrentWindow } from "@tauri-apps/api/window"

/**
 * The web context menu ("Reload", "Inspect Element") belongs to a page, not
 * to an app. It stays where it does a job: in fields and on selectable text.
 */
function allowsContextMenu(target: EventTarget | null): boolean {
  if (!(target instanceof Element)) return false
  if (target.closest("input, textarea, [contenteditable='true']")) return true
  const style = getComputedStyle(target)
  return (style.userSelect || style.webkitUserSelect) !== "none"
}

/**
 * Makes the page behave like window chrome inside Tauri: `data-window` on the
 * root says whether the window is key (an inactive window greys its
 * selection, see `selection-emphasized`), and the web context menu is
 * suppressed outside text. A plain browser keeps its defaults.
 */
export function installNativeChrome(): void {
  if (!("__TAURI_INTERNALS__" in window)) return

  const root = document.documentElement
  void getCurrentWindow()
    .onFocusChanged(({ payload: focused }) => {
      root.dataset.window = focused ? "active" : "inactive"
    })
    .catch(() => undefined)

  document.addEventListener("contextmenu", (event) => {
    if (!allowsContextMenu(event.target)) event.preventDefault()
  })
}
