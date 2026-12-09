import {
  ArrowUpRight,
  Bot,
  MessageCircleQuestion,
  RotateCw,
  ShieldAlert,
  SquareTerminal,
} from "lucide-react"

import type { RunningRow } from "@/lib/api"
import { formatCost } from "@/lib/format"
import { elapsed } from "@/tray/text"

const ROW =
  "flex h-7 w-full items-center gap-2 rounded-lg px-2 text-left transition-[background-color,scale] duration-100 ease-out outline-none hover:bg-foreground/5 focus-visible:bg-foreground/5 focus-visible:ring-3 focus-visible:ring-ring active:scale-[0.98] active:bg-foreground/10"

/* What the leading slot says: waiting on you (warning tone, it is the one
   thing here that needs you), retrying, or just running (a quiet bullet). */
function Marker({ session }: { session: RunningRow }) {
  if (session.waiting === "permission") {
    return (
      <ShieldAlert
        aria-label="Waiting for your permission"
        className="size-3.5 shrink-0 text-warning"
      />
    )
  }
  if (session.waiting === "question") {
    return (
      <MessageCircleQuestion
        aria-label="Waiting for your answer"
        className="size-3.5 shrink-0 text-warning"
      />
    )
  }
  if (session.retry !== null) {
    return (
      <RotateCw
        aria-label={`Retrying, attempt ${session.retry}`}
        className="size-3.5 shrink-0 text-muted-foreground"
      />
    )
  }
  return (
    <span
      aria-hidden
      className="flex size-3.5 shrink-0 items-center justify-center"
    >
      <span className="size-1.5 rounded-full bg-muted-foreground/50" />
    </span>
  )
}

function Jobs({ jobs }: { jobs: RunningRow["jobs"] }) {
  const shells = jobs.shells + jobs.other
  if (shells === 0 && jobs.subagents === 0) return null
  return (
    <span className="flex shrink-0 items-center gap-1.5 text-xs tracking-micro text-muted-foreground tabular-nums">
      {jobs.subagents > 0 && (
        <span
          className="flex items-center gap-0.5"
          title={`${jobs.subagents} running subagent${jobs.subagents === 1 ? "" : "s"}`}
        >
          <Bot className="size-3" />
          {jobs.subagents}
        </span>
      )}
      {shells > 0 && (
        <span
          className="flex items-center gap-0.5"
          title={`${shells} background job${shells === 1 ? "" : "s"}`}
        >
          <SquareTerminal className="size-3" />
          {shells}
        </span>
      )}
    </span>
  )
}

interface RunningListProps {
  sessions: RunningRow[]
  /** Every running session; more than `sessions` adds a "Show more" row. */
  total: number
  onOpen: (session: RunningRow) => void
  onShowAll: () => void
}

export function RunningList({
  sessions,
  total,
  onOpen,
  onShowAll,
}: RunningListProps) {
  if (sessions.length === 0) {
    return (
      <p className="flex flex-1 items-center justify-center text-xs text-muted-foreground">
        Nothing running right now
      </p>
    )
  }
  const hidden = total - sessions.length

  return (
    <ul aria-label="Running sessions" className="-mx-1 flex flex-col">
      {sessions.map((session) => (
        <li key={`${session.serviceKey}/${session.id}`}>
          <button type="button" onClick={() => onOpen(session)} className={ROW}>
            <Marker session={session} />
            <span className="min-w-0 flex-1 truncate text-sm font-medium tracking-title">
              {session.title || session.id}
            </span>
            {session.retry !== null && session.waiting === null && (
              <span className="shrink-0 text-xs tracking-micro text-muted-foreground tabular-nums">
                retry {session.retry}
              </span>
            )}
            <Jobs jobs={session.jobs} />
            {session.agent && (
              <span className="max-w-20 shrink-0 truncate text-xs tracking-micro text-muted-foreground">
                {session.agent}
              </span>
            )}
            <span className="w-7 shrink-0 text-right text-xs tracking-micro text-muted-foreground tabular-nums">
              {elapsed(session.timeCreated)}
            </span>
            <span className="min-w-12 shrink-0 text-right text-xs font-medium tabular-nums">
              {formatCost(session.cost)}
            </span>
          </button>
        </li>
      ))}
      {hidden > 0 && (
        <li>
          <button type="button" onClick={onShowAll} className={ROW}>
            <span aria-hidden className="size-3.5 shrink-0" />
            <span className="flex-1 text-sm text-muted-foreground">
              Show {hidden} more
            </span>
            <ArrowUpRight className="size-3.5 text-muted-foreground" />
          </button>
        </li>
      )}
    </ul>
  )
}
