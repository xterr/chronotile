import type { KeyboardEvent, Ref } from "react"
import { ChevronRight, CircleCheck, CircleX, CirclePause } from "lucide-react"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { TableCell, TableRow } from "@/components/ui/table"
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip"
import type { SessionOutcome, SessionRow } from "@/lib/api"
import { formatCost, formatCount, formatDate, formatTokens } from "@/lib/format"
import { sessionProjectName } from "@/lib/paths"
import { cn } from "@/lib/utils"

export const SESSION_COLUMNS = 8
export const SESSION_INDENT = 20

const OUTCOMES: Record<
  SessionOutcome,
  { label: string; icon: typeof CircleCheck; tone: string }
> = {
  succeeded: {
    label: "Succeeded",
    icon: CircleCheck,
    tone: "bg-success/10 text-success",
  },
  failed: {
    label: "Failed",
    icon: CircleX,
    tone: "bg-destructive/10 text-destructive",
  },
  interrupted: {
    label: "Interrupted",
    icon: CirclePause,
    tone: "bg-warning/12 text-warning",
  },
}

function OutcomeBadge({ outcome }: { outcome: SessionOutcome | null }) {
  if (outcome === null) return <span className="text-muted-foreground">—</span>
  const { label, icon: Icon, tone } = OUTCOMES[outcome]
  return (
    <Badge className={tone}>
      <Icon />
      {label}
    </Badge>
  )
}

interface SessionTableRowProps {
  session: SessionRow
  depth: number
  expanded: boolean
  /** Children are not nested while searching, so the expander is hidden. */
  expandable: boolean
  showService: boolean
  focused: boolean
  rowRef: Ref<HTMLTableRowElement>
  onToggle: () => void
  onOpen: () => void
  onFocus: () => void
  onKeyDown: (event: KeyboardEvent) => void
}

export function SessionTableRow({
  session,
  depth,
  expanded,
  expandable,
  showService,
  focused,
  rowRef,
  onToggle,
  onOpen,
  onFocus,
  onKeyDown,
}: SessionTableRowProps) {
  const title = session.title || session.id
  return (
    <TableRow
      ref={rowRef}
      tabIndex={focused ? 0 : -1}
      // A list row, not a link: no pointer, no text selection. Keyboard
      // focus is the emphasised selection, hover only a faint wash.
      className="cursor-default outline-none select-none hover:bg-muted focus-visible:selection-emphasized"
      onFocus={onFocus}
      onKeyDown={onKeyDown}
      onClick={onOpen}
    >
      <TableCell className="max-w-80">
        <div
          className="flex items-center gap-1"
          style={{ paddingLeft: depth * SESSION_INDENT }}
        >
          {expandable && session.childCount > 0 ? (
            <Button
              variant="ghost"
              size="icon-xs"
              aria-expanded={expanded}
              aria-label={`${expanded ? "Collapse" : "Expand"} ${title}`}
              onClick={(event) => {
                event.stopPropagation()
                onToggle()
              }}
            >
              <ChevronRight
                className={cn(
                  "transition-transform duration-150 ease-out",
                  expanded && "rotate-90"
                )}
              />
            </Button>
          ) : (
            <span className="size-6 shrink-0" />
          )}
          {!expandable && session.parentId !== null && (
            <Badge variant="secondary" className="shrink-0">
              sub
            </Badge>
          )}
          <span className="truncate font-medium">{title}</span>
          {session.childCount > 0 && (
            <span className="shrink-0 text-xs text-muted-foreground tabular-nums">
              {formatCount(session.childCount)}
            </span>
          )}
          {showService && (
            <Badge variant="outline" className="ml-1 shrink-0 font-normal">
              {session.serviceName}
            </Badge>
          )}
        </div>
      </TableCell>
      <TableCell className="max-w-48 truncate text-muted-foreground">
        <Tooltip>
          <TooltipTrigger
            render={
              <span>
                {sessionProjectName(session.projectName, session.directory)}
              </span>
            }
          />
          <TooltipContent>{session.directory}</TooltipContent>
        </Tooltip>
      </TableCell>
      <TableCell className="max-w-36 truncate text-muted-foreground">
        {session.agent ?? "—"}
      </TableCell>
      <TableCell className="max-w-44 truncate text-muted-foreground">
        {session.model ?? "—"}
      </TableCell>
      <TableCell>
        <OutcomeBadge outcome={session.outcome} />
      </TableCell>
      <TableCell className="text-right tabular-nums">
        {formatCost(session.cost)}
      </TableCell>
      <TableCell className="text-right tabular-nums">
        {formatTokens(session.tokens)}
      </TableCell>
      <TableCell className="text-right tabular-nums">
        {formatDate(session.timeUpdated)}
      </TableCell>
    </TableRow>
  )
}
