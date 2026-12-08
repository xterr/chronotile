import { useEffect } from "react"
import { listen, type UnlistenFn } from "@tauri-apps/api/event"

/**
 * Subscribes to a backend event for the component's lifetime. `listen`
 * resolves asynchronously, so an unmount that wins the race unsubscribes as
 * soon as the registration lands. `handler` must be stable (useCallback).
 */
export function useTauriEvent(event: string, handler: () => void): void {
  useEffect(() => {
    let disposed = false
    let unlisten: UnlistenFn | null = null
    void listen(event, () => handler()).then((stop) => {
      if (disposed) stop()
      else unlisten = stop
    })
    return () => {
      disposed = true
      unlisten?.()
    }
  }, [event, handler])
}
