import { useId } from "react"

import { cn } from "@/lib/utils"

/* A fixed viewBox stretched to the card. The stroke opts out of the scale
   (non-scaling-stroke) and the end-point dot is HTML, so neither distorts. */
const WIDTH = 100
const HEIGHT = 40
/** Headroom so the line never touches the top edge. */
const TOP = 4

interface SparkAreaProps {
  values: number[]
  className?: string
}

export function SparkArea({ values, className }: SparkAreaProps) {
  const gradientId = useId()
  const max = Math.max(...values, 0)
  const step = values.length > 1 ? WIDTH / (values.length - 1) : WIDTH
  const points = values.map((value, index) => {
    const y = max > 0 ? HEIGHT - (value / max) * (HEIGHT - TOP) : HEIGHT - 1
    return [index * step, y] as const
  })
  const line = points.map(([x, y]) => `${x},${y}`).join(" L")
  const last = points[points.length - 1] ?? [WIDTH, HEIGHT]
  const active = max > 0

  return (
    <div className={cn("relative", className)}>
      <svg
        viewBox={`0 0 ${WIDTH} ${HEIGHT}`}
        preserveAspectRatio="none"
        aria-hidden
        className="block size-full overflow-visible"
      >
        <defs>
          <linearGradient id={gradientId} x1="0" x2="0" y1="0" y2="1">
            <stop offset="0" stopColor="var(--chart-2)" stopOpacity={0.32} />
            <stop offset="1" stopColor="var(--chart-2)" stopOpacity={0} />
          </linearGradient>
        </defs>
        {active && (
          <path
            d={`M${line} L${WIDTH},${HEIGHT} L0,${HEIGHT} Z`}
            fill={`url(#${gradientId})`}
          />
        )}
        <path
          d={`M${line}`}
          fill="none"
          vectorEffect="non-scaling-stroke"
          strokeWidth={1.5}
          strokeLinejoin="round"
          strokeLinecap="round"
          className={active ? "stroke-chart-2" : "stroke-foreground/15"}
        />
      </svg>
      {active && (
        <span
          aria-hidden
          className="absolute size-1.5 -translate-1/2 rounded-full bg-chart-2 ring-2 ring-chart-2/25"
          style={{
            left: `${(last[0] / WIDTH) * 100}%`,
            top: `${(last[1] / HEIGHT) * 100}%`,
          }}
        />
      )}
    </div>
  )
}
