import type { RangePreset } from "@/state/dashboard-context"

const PRESET_DAYS: Record<"7d" | "30d" | "90d", number> = {
  "7d": 7,
  "30d": 30,
  "90d": 90,
}

/** Local midnight of the day containing `ms`. */
export function dayStart(ms: number): number {
  const day = new Date(ms)
  day.setHours(0, 0, 0, 0)
  return day.getTime()
}

/** Local midnight `days` calendar days after `dayMs` (DST-safe, unlike adding 86.4M ms). */
export function addDays(dayMs: number, days: number): number {
  const day = new Date(dayMs)
  day.setDate(day.getDate() + days)
  return day.getTime()
}

/** Parses a yyyy-mm-dd input as local midnight. */
function parseDay(value: string): number | null {
  const [year, month, day] = value.split("-").map(Number)
  if (!year || !month || !day) return null
  return new Date(year, month - 1, day).getTime()
}

/**
 * Inclusive start of a preset. "7d" is today plus the six days before it, so
 * the window starts at local midnight six days ago; MTD starts on the 1st.
 */
export function presetStart(
  range: Exclude<RangePreset, "all" | "custom">,
  anchor: number
): number {
  if (range === "mtd") {
    const start = new Date(anchor)
    start.setDate(1)
    return start.getTime()
  }
  return addDays(anchor, -(PRESET_DAYS[range] - 1))
}

/**
 * Bounds of a custom range: `from` inclusive, `to` exclusive. The picked end
 * day is included, so `to` is the local midnight after it.
 */
export function customBounds(
  customFrom: string | null,
  customTo: string | null
): { from: number | null; to: number | null } {
  const from = customFrom ? parseDay(customFrom) : null
  const end = customTo ? parseDay(customTo) : null
  return { from, to: end === null ? null : addDays(end, 1) }
}
