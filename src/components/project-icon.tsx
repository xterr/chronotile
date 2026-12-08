import { Folder } from "lucide-react"

import { cn } from "@/lib/utils"

/** The project's own icon (a data: URL from OpenCode) or a folder. */
export function ProjectIcon({
  iconUrl,
  className,
}: {
  iconUrl: string | null
  className?: string
}) {
  if (iconUrl) {
    return (
      <img
        src={iconUrl}
        alt=""
        aria-hidden
        className={cn("size-4 shrink-0 rounded-xs object-cover", className)}
      />
    )
  }
  return (
    <Folder
      aria-hidden
      className={cn("size-4 shrink-0 text-muted-foreground", className)}
    />
  )
}
