import { cn } from "@/lib/utils"

/* Drawn in a fixed viewBox stretched to the card: bars are plain rects, so the
   non-uniform scale is invisible. Every hour keeps a stub so the day reads as
   a 24-slot axis even when it is mostly empty. */
const SLOT = 10
const BAR = 7
const HEIGHT = 40
const STUB = 2

interface SparkBarsProps {
  values: number[]
  /** Index of the current slot: highlighted; later slots are faint. */
  current: number
  className?: string
}

export function SparkBars({ values, current, className }: SparkBarsProps) {
  const max = Math.max(...values, 0)
  return (
    <svg
      viewBox={`0 0 ${values.length * SLOT} ${HEIGHT}`}
      preserveAspectRatio="none"
      aria-hidden
      className={cn("block w-full", className)}
    >
      {values.map((value, index) => {
        const height = max > 0 ? Math.max(STUB, (value / max) * HEIGHT) : STUB
        return (
          <rect
            key={index}
            x={index * SLOT + (SLOT - BAR) / 2}
            y={HEIGHT - height}
            width={BAR}
            height={height}
            rx={1.5}
            className={cn(
              "transition-[y,height] duration-250 ease-out",
              index === current
                ? "fill-primary dark:fill-chart-1"
                : index < current
                  ? "fill-foreground/25"
                  : "fill-foreground/8"
            )}
          />
        )
      })}
    </svg>
  )
}
