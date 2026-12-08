import type { TokenTotals } from "@/lib/api"

export function formatCost(value: number): string {
  if (value >= 1000) return `$${(value / 1000).toFixed(2)}k`
  if (value >= 1) return `$${value.toFixed(2)}`
  // Sub-dollar costs keep up to four decimals so a fraction of a cent stays
  // visible, without padding ($0.36, not $0.3600) and without dropping below
  // the two decimals currency is normally written with ($0.50, not $0.5).
  const significant = value.toFixed(4).replace(/0+$/, "").split(".")[1] ?? ""
  return `$${value.toFixed(Math.max(2, significant.length))}`
}

/** Every token the provider counted: reasoning is billed separately from output. */
export function sumTokens(tokens: TokenTotals): number {
  return (
    tokens.input +
    tokens.output +
    tokens.reasoning +
    tokens.cacheRead +
    tokens.cacheWrite
  )
}

export function formatTokens(value: number): string {
  if (value >= 1_000_000_000) return `${(value / 1_000_000_000).toFixed(2)}B`
  if (value >= 1_000_000) return `${(value / 1_000_000).toFixed(2)}M`
  if (value >= 1_000) return `${(value / 1_000).toFixed(1)}k`
  return `${value}`
}

export function formatPercent(fraction: number): string {
  return `${(fraction * 100).toFixed(fraction < 0.1 ? 1 : 0)}%`
}

export function formatCount(value: number): string {
  return new Intl.NumberFormat("en-US").format(value)
}

export function formatDuration(ms: number): string {
  if (ms >= 60_000) return `${(ms / 60_000).toFixed(1)}m`
  if (ms >= 1_000) return `${(ms / 1_000).toFixed(1)}s`
  return `${Math.round(ms)}ms`
}

export function formatDate(ts: number): string {
  return new Date(ts).toLocaleDateString("en-US", {
    month: "short",
    day: "numeric",
    year: "numeric",
  })
}

export function formatRelativeTime(ts: number): string {
  const diff = Math.max(0, Date.now() - ts)
  if (diff < 60_000) return "just now"
  if (diff < 3_600_000) return `${Math.floor(diff / 60_000)}m ago`
  if (diff < 86_400_000) return `${Math.floor(diff / 3_600_000)}h ago`
  return `${Math.floor(diff / 86_400_000)}d ago`
}

export const CHART_COLORS = [
  "var(--chart-1)",
  "var(--chart-2)",
  "var(--chart-3)",
  "var(--chart-4)",
  "var(--chart-5)",
  "var(--chart-6)",
  "var(--chart-7)",
  "var(--chart-8)",
]

export function chartColor(index: number): string {
  return CHART_COLORS[index % CHART_COLORS.length]
}
