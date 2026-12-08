import { useState } from "react"
import {
  Brain,
  ChevronRight,
  Info,
  Shrink,
  Sparkles,
  Terminal,
  Wrench,
} from "lucide-react"

import { Badge } from "@/components/ui/badge"
import type { PartView } from "@/lib/api"
import { formatDuration } from "@/lib/format"
import { cn } from "@/lib/utils"

const CHIP = "flex items-center gap-2 rounded-md bg-muted/60 px-2 py-1 text-xs"

function Truncated({ part }: { part: PartView }) {
  return part.truncated ? (
    <span className="text-muted-foreground not-italic">… truncated</span>
  ) : null
}

function StatusBadge({ status }: { status: string | null }) {
  switch (status) {
    case null:
    case "completed":
      return null
    case "error":
    case "failed":
      return (
        <Badge variant="destructive" className="h-4 px-1 text-2xs">
          {status}
        </Badge>
      )
    default:
      return (
        <Badge variant="secondary" className="h-4 px-1 text-2xs">
          {status}
        </Badge>
      )
  }
}

function ReasoningPart({ part }: { part: PartView }) {
  const [open, setOpen] = useState(false)
  return (
    <div className="flex flex-col gap-1">
      <button
        type="button"
        aria-expanded={open}
        onClick={() => setOpen((current) => !current)}
        className="flex w-fit items-center gap-1 rounded-md text-xs text-muted-foreground transition-colors duration-150 ease-out hover:text-foreground"
      >
        <ChevronRight
          className={cn(
            "size-3 transition-transform duration-150 ease-out",
            open && "rotate-90"
          )}
        />
        <Brain className="size-3" />
        Reasoning
      </button>
      {open && (
        <div className="border-l-2 border-muted pl-2 text-xs text-muted-foreground italic">
          <p className="whitespace-pre-wrap">{part.text}</p>
          <Truncated part={part} />
        </div>
      )}
    </div>
  )
}

function ToolPart({ part }: { part: PartView }) {
  return (
    <div className={CHIP}>
      <Wrench className="size-3 shrink-0 text-muted-foreground" />
      <span className="font-medium">{part.tool}</span>
      {part.text && (
        <span className="truncate text-muted-foreground">{part.text}</span>
      )}
      <span className="ml-auto flex shrink-0 items-center gap-2">
        <StatusBadge status={part.status} />
        {part.durationMs !== null && (
          <span className="text-muted-foreground tabular-nums">
            {formatDuration(part.durationMs)}
          </span>
        )}
      </span>
    </div>
  )
}

/** One line of a transcript message, by part kind. */
export function TranscriptPart({ part }: { part: PartView }) {
  switch (part.kind) {
    case "text":
      return (
        <div className="text-sm">
          <p className="whitespace-pre-wrap">{part.text}</p>
          <Truncated part={part} />
        </div>
      )
    case "reasoning":
      return <ReasoningPart part={part} />
    case "tool":
      return <ToolPart part={part} />
    case "shell":
      return (
        <div className={cn(CHIP, "items-start font-mono")}>
          <Terminal className="mt-0.5 size-3 shrink-0 text-muted-foreground" />
          <span className="min-w-0 flex-1 whitespace-pre-wrap">
            {part.text}
          </span>
          <StatusBadge status={part.status} />
          {part.durationMs !== null && (
            <span className="shrink-0 font-sans text-muted-foreground tabular-nums">
              {formatDuration(part.durationMs)}
            </span>
          )}
        </div>
      )
    case "skill":
      return (
        <div className={CHIP}>
          <Sparkles className="size-3 shrink-0 text-muted-foreground" />
          <span className="font-medium">{part.text ?? part.tool}</span>
        </div>
      )
    case "compaction":
      return (
        <div className={cn(CHIP, "text-muted-foreground")}>
          <Shrink className="size-3 shrink-0" />
          <span>{part.text ?? "Context compacted"}</span>
          <span className="ml-auto">
            <StatusBadge status={part.status} />
          </span>
        </div>
      )
    case "notice":
      return (
        <div className="flex items-center justify-center gap-1.5 text-xs text-muted-foreground">
          <Info className="size-3 shrink-0" />
          <span>{part.text}</span>
        </div>
      )
    default:
      return unknownPart(part.kind)
  }
}

/** Compile-time exhaustiveness; a kind added later by the backend renders nothing. */
function unknownPart(kind: never): null {
  void kind
  return null
}
