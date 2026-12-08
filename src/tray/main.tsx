import { StrictMode } from "react"
import { createRoot } from "react-dom/client"

import "@/index.css"
import { installNativeChrome } from "@/lib/native-chrome"
import { TrayApp } from "@/tray/tray-app"
import { followTheme } from "@/tray/theme"

followTheme()
installNativeChrome()

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <TrayApp />
  </StrictMode>
)
