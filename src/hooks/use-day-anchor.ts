import { useEffect, useState } from "react"

import { addDays, dayStart } from "@/lib/range"

/** Slack past midnight so the timer never lands a hair before the new day. */
const MIDNIGHT_SLACK_MS = 1000

/**
 * Local midnight of today. Ranges are anchored to it, so it must move when the
 * date does: a timer fires just after the next midnight, and focus re-checks it
 * because a sleeping machine can skip the timer entirely. Setting an unchanged
 * value is a no-op, so query keys stay stable within a day.
 */
export function useDayAnchor(): number {
  const [anchor, setAnchor] = useState(() => dayStart(Date.now()))

  useEffect(() => {
    const sync = () => setAnchor(dayStart(Date.now()))
    const untilMidnight = addDays(anchor, 1) - Date.now() + MIDNIGHT_SLACK_MS
    const timer = window.setTimeout(sync, Math.max(MIDNIGHT_SLACK_MS, untilMidnight))
    const onVisible = () => {
      if (document.visibilityState === "visible") sync()
    }
    window.addEventListener("focus", sync)
    document.addEventListener("visibilitychange", onVisible)
    return () => {
      window.clearTimeout(timer)
      window.removeEventListener("focus", sync)
      document.removeEventListener("visibilitychange", onVisible)
    }
  }, [anchor])

  return anchor
}
