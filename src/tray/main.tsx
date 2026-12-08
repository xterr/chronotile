import { StrictMode } from "react"
import { createRoot } from "react-dom/client"

import "@/index.css"
import { TrayApp } from "@/tray/tray-app"
import { followTheme } from "@/tray/theme"

followTheme()

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <TrayApp />
  </StrictMode>
)
