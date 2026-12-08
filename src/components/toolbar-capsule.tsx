import type { ComponentProps } from "react"

import { cn } from "@/lib/utils"

/**
 * One group of toolbar controls: a plain row on every platform. The controls
 * carry their own hairline language, so nothing here is glass.
 */
export function ToolbarCapsule({ className, ...props }: ComponentProps<"div">) {
  return (
    <div
      data-slot="toolbar-capsule"
      className={cn("flex items-center", className)}
      {...props}
    />
  )
}

/** A short 0.5px hairline between toolbar groups. */
export function ToolbarDivider({ className }: { className?: string }) {
  return (
    <span
      aria-hidden
      className={cn("h-4 w-[0.5px] shrink-0 bg-(--control-divider)", className)}
    />
  )
}
