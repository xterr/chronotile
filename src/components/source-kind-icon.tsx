import { Database, Terminal } from "lucide-react"

import type { SourceKind } from "@/lib/api"
import { cn } from "@/lib/utils"

export function SourceKindIcon({
  kind,
  className,
}: {
  kind: SourceKind
  className?: string
}) {
  const Icon = kind === "opencode" ? Database : Terminal
  const label =
    kind === "opencode" ? "opencode database" : "Claude Code transcripts"
  return (
    <Icon
      role="img"
      aria-label={label}
      className={cn("size-4 shrink-0 text-muted-foreground", className)}
    />
  )
}
