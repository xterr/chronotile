/**
 * Which native window material sits behind the page: Liquid Glass (or the
 * sidebar material) on macOS, Mica on Windows. Empty on Linux and in a plain
 * browser, which keep the solid look. Every glass style is scoped to it.
 */
export type GlassPlatform = "mac" | "win" | ""

function detectGlass(): GlassPlatform {
  if (!("__TAURI_INTERNALS__" in window)) return ""
  const agent = navigator.userAgent
  if (agent.includes("Mac OS X")) return "mac"
  if (agent.includes("Windows")) return "win"
  return ""
}

export const GLASS: GlassPlatform = detectGlass()

/**
 * The macOS title bar is an overlay, so these regions move the window (deep:
 * the whole subtree, except buttons and other controls). Elsewhere the native
 * title bar still does.
 */
export const DRAG_REGION = GLASS === "mac" ? "deep" : undefined
