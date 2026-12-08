import { getCurrentWindow } from "@tauri-apps/api/window"

/* The main window's ThemeProvider owns the choice and stores it under this key;
   the popover shares its origin, so it only has to follow along. */
const THEME_STORAGE_KEY = "theme"
const COLOR_SCHEME_QUERY = "(prefers-color-scheme: dark)"

type Theme = "dark" | "light" | "system"

function storedTheme(): Theme {
  const value = localStorage.getItem(THEME_STORAGE_KEY)
  switch (value) {
    case "dark":
    case "light":
      return value
    default:
      return "system"
  }
}

function applyTheme(): void {
  const theme = storedTheme()
  const dark =
    theme === "system"
      ? window.matchMedia(COLOR_SCHEME_QUERY).matches
      : theme === "dark"
  const root = document.documentElement
  root.classList.toggle("dark", dark)
  root.classList.toggle("light", !dark)
  root.style.colorScheme = dark ? "dark" : "light"
  // The native glass must match the tokens, or dark text lands on dark glass.
  void getCurrentWindow()
    .setTheme(theme === "system" ? null : theme)
    .catch(() => undefined)
}

/** Applies the stored theme now and whenever it or the system appearance changes. */
export function followTheme(): void {
  applyTheme()
  window.matchMedia(COLOR_SCHEME_QUERY).addEventListener("change", applyTheme)
  window.addEventListener("storage", (event) => {
    if (event.key === THEME_STORAGE_KEY) applyTheme()
  })
}
