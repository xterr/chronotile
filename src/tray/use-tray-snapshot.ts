import { useCallback, useEffect, useRef, useState } from "react"

import { useTauriEvent } from "@/hooks/use-tauri-event"
import {
  ATTENTION_CHANGED_EVENT,
  DATA_CHANGED_EVENT,
  LIVE_CHANGED_EVENT,
  SERVICES_CHANGED_EVENT,
  api,
  type TraySnapshot,
} from "@/lib/api"
import { SETTINGS_STORAGE_KEY, loadSettings } from "@/state/settings-context"

/* The dashboard's service selection, resolved the way DashboardProvider does
   it: keys that no longer exist are dropped, and an empty remainder (or no
   selection at all) means every service. */
async function selectedServices(): Promise<string[]> {
  const known = (await api.listServices()).map((service) => service.key)
  const picked =
    loadSettings().activeServices?.filter((key) => known.includes(key)) ?? []
  return picked.length > 0 ? picked : known
}

/**
 * The latest tray snapshot. The backend pushes changes, so this refetches on
 * mount, when the popover gains focus, and on the data, live, services and
 * attention events; never on a timer. The previous snapshot stays on screen while a
 * refresh is in flight, and refreshes requested meanwhile collapse into one.
 */
export function useTraySnapshot(): TraySnapshot | null {
  const [snapshot, setSnapshot] = useState<TraySnapshot | null>(null)
  const inFlight = useRef(false)
  const queued = useRef(false)

  const refresh = useCallback(() => {
    if (inFlight.current) {
      queued.current = true
      return
    }
    inFlight.current = true
    void (async () => {
      do {
        queued.current = false
        try {
          setSnapshot(await api.traySnapshot(await selectedServices()))
        } catch {
          // Keep showing the last snapshot; the next event or focus retries.
        }
      } while (queued.current)
      inFlight.current = false
    })()
  }, [])

  useEffect(() => {
    refresh()
    const onStorage = (event: StorageEvent) => {
      if (event.key === SETTINGS_STORAGE_KEY) refresh()
    }
    window.addEventListener("focus", refresh)
    window.addEventListener("storage", onStorage)
    return () => {
      window.removeEventListener("focus", refresh)
      window.removeEventListener("storage", onStorage)
    }
  }, [refresh])

  useTauriEvent(DATA_CHANGED_EVENT, refresh)
  useTauriEvent(LIVE_CHANGED_EVENT, refresh)
  useTauriEvent(SERVICES_CHANGED_EVENT, refresh)
  useTauriEvent(ATTENTION_CHANGED_EVENT, refresh)

  return snapshot
}
