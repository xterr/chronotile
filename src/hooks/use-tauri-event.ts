import { useEffect } from "react"
import { listen, type UnlistenFn } from "@tauri-apps/api/event"

/**
 * Subscribes to a backend event for the component's lifetime. `listen`
 * resolves asynchronously, so an unmount that wins the race unsubscribes as
 * soon as the registration lands. `handler` must be stable (useCallback) and
 * receives the event payload.
 */
export function useTauriEvent<T = unknown>(
  event: string,
  handler: (payload: T) => void
): void {
  useEffect(() => {
    let disposed = false
    let unlisten: UnlistenFn | null = null
    void listen<T>(event, (message) => handler(message.payload)).then(
      (stop) => {
        if (disposed) stop()
        else unlisten = stop
      }
    )
    return () => {
      disposed = true
      unlisten?.()
    }
  }, [event, handler])
}
