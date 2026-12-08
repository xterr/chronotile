/** "anthropic/claude-opus-5.5" → "opus-5.5": the popover has no room for vendors. */
export function shortModel(key: string): string {
  const model = key.slice(key.lastIndexOf("/") + 1)
  return model.replace(/^claude-/, "")
}

/** Time since `since` as "4m", "2h" or "3d"; under a minute reads "now". */
export function elapsed(since: number, now: number = Date.now()): string {
  const minutes = Math.floor(Math.max(0, now - since) / 60_000)
  if (minutes < 1) return "now"
  if (minutes < 60) return `${minutes}m`
  const hours = Math.floor(minutes / 60)
  if (hours < 24) return `${hours}h`
  return `${Math.floor(hours / 24)}d`
}
