import type { SessionRow } from "@/lib/api"
import { formatCost } from "@/lib/format"
import { elapsed } from "@/tray/text"

interface RunningListProps {
  sessions: SessionRow[]
  onOpen: (session: SessionRow) => void
}

export function RunningList({ sessions, onOpen }: RunningListProps) {
  if (sessions.length === 0) {
    return (
      <p className="flex flex-1 items-center justify-center text-xs text-muted-foreground">
        Nothing running right now
      </p>
    )
  }

  return (
    <ul aria-label="Running sessions" className="-mx-1 flex flex-col">
      {sessions.map((session) => (
        <li key={`${session.serviceKey}/${session.id}`}>
          <button
            type="button"
            onClick={() => onOpen(session)}
            className="flex h-7 w-full items-center gap-2 rounded-lg px-2 text-left transition-[background-color,scale] duration-100 ease-out outline-none hover:bg-foreground/5 focus-visible:bg-foreground/5 focus-visible:ring-2 focus-visible:ring-ring/50 active:scale-[0.98] active:bg-foreground/10"
          >
            <span className="min-w-0 flex-1 truncate text-sm font-medium tracking-title">
              {session.title || session.id}
            </span>
            {session.agent && (
              <span className="max-w-20 shrink-0 truncate text-2xs tracking-micro text-muted-foreground">
                {session.agent}
              </span>
            )}
            <span className="w-7 shrink-0 text-right text-2xs tracking-micro text-muted-foreground tabular-nums">
              {elapsed(session.timeCreated)}
            </span>
            <span className="min-w-12 shrink-0 text-right text-xs font-medium tabular-nums">
              {formatCost(session.cost)}
            </span>
          </button>
        </li>
      ))}
    </ul>
  )
}
