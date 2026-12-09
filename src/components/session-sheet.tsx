import { useCallback } from "react"
import {
  AlertCircle,
  Bot,
  Info,
  Shrink,
  Sparkles,
  SquareTerminal,
  Terminal,
  User,
} from "lucide-react"

import { TranscriptPart } from "@/components/transcript-part"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetHeader,
  SheetTitle,
} from "@/components/ui/sheet"
import { Skeleton } from "@/components/ui/skeleton"
import { useInfiniteQuery, useQuery } from "@tanstack/react-query"
import { useTauriEvent } from "@/hooks/use-tauri-event"
import {
  LIVE_CHANGED_EVENT,
  api,
  type JobView,
  type MessageView,
  type SessionRow,
} from "@/lib/api"
import { formatCost, formatCount, formatTokens } from "@/lib/format"
import { elapsed } from "@/tray/text"
import { cn } from "@/lib/utils"

/** Messages per page; the API caps a page at 200. */
const PAGE_SIZE = 50

/** Header icon and label per message kind; unknown kinds fall back to a notice. */
function messageHeader(message: MessageView): {
  icon: typeof Bot
  label: string
} {
  switch (message.kind) {
    case "user":
      return { icon: User, label: "You" }
    case "assistant":
      return { icon: Bot, label: message.model ?? "assistant" }
    case "shell":
      return { icon: Terminal, label: "Shell" }
    case "skill":
      return { icon: Sparkles, label: "Skill" }
    case "compaction":
      return { icon: Shrink, label: "Compaction" }
    default:
      return { icon: Info, label: message.kind }
  }
}

function Message({ message }: { message: MessageView }) {
  // Status lines (turn ended, agent or model switched, …) are not speech; they
  // read as a divider between turns rather than as a message card.
  const noticeOnly =
    message.parts.length > 0 &&
    message.parts.every((part) => part.kind === "notice")
  if (noticeOnly) {
    return (
      <div className="flex flex-col gap-1 py-0.5">
        {message.parts.map((part, index) => (
          <TranscriptPart key={index} part={part} />
        ))}
      </div>
    )
  }

  const { icon: Icon, label } = messageHeader(message)
  const isUser = message.kind === "user"
  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex items-center gap-2 text-xs text-muted-foreground">
        <Icon className={cn("size-3.5", isUser && "text-primary")} />
        <span className="font-medium text-foreground">{label}</span>
        {message.agent && !isUser && (
          <Badge variant="secondary" className="h-4 px-1 text-2xs">
            {message.agent}
          </Badge>
        )}
        <span className="ml-auto flex items-center gap-2 tabular-nums">
          {message.tokens !== null && message.tokens > 0 && (
            <span>{formatTokens(message.tokens)} tokens</span>
          )}
          {message.cost !== null && message.cost > 0 && (
            <span>{formatCost(message.cost)}</span>
          )}
          {new Date(message.timeCreated).toLocaleTimeString("en-US", {
            hour: "2-digit",
            minute: "2-digit",
          })}
        </span>
      </div>
      {message.error && (
        <div className="flex items-center gap-1.5 text-xs text-destructive">
          <AlertCircle className="size-3" />
          {message.error}
        </div>
      )}
      {/* A white well on the sheet's window grey; your own turns carry a
          faint accent tint. */}
      <div
        className={cn(
          "flex flex-col gap-1.5 rounded-lg p-3",
          isUser
            ? "bg-[color-mix(in_srgb,var(--primary)_7%,var(--card))] ring-[0.5px] ring-primary/32"
            : "bg-card shadow-(--card-shadow)"
        )}
      >
        {message.parts.length === 0 ? (
          <p className="text-xs text-muted-foreground italic">no content</p>
        ) : (
          message.parts.map((part, index) => (
            <TranscriptPart key={index} part={part} />
          ))
        )}
      </div>
    </div>
  )
}

/** Running shells and subagents: live from the service, never stored. */
function RunningJobs({ jobs }: { jobs: JobView[] }) {
  return (
    <section
      aria-label="Background jobs"
      className="flex flex-col gap-1 rounded-lg bg-card p-3 shadow-(--card-shadow)"
    >
      <h3 className="text-xs font-medium text-muted-foreground">
        Running in the background
      </h3>
      <ul className="flex flex-col gap-1">
        {jobs.map((job, index) => {
          const Icon = job.kind === "subagent" ? Bot : SquareTerminal
          return (
            <li key={index} className="flex items-center gap-2 text-sm">
              <Icon className="size-3.5 shrink-0 text-muted-foreground" />
              <span
                className={cn(
                  "min-w-0 flex-1 truncate",
                  job.kind === "shell" && "font-mono text-xs"
                )}
              >
                {job.title}
              </span>
              {job.agent && (
                <Badge variant="secondary" className="h-4 px-1 text-2xs">
                  {job.agent}
                </Badge>
              )}
              <span className="shrink-0 text-xs text-muted-foreground tabular-nums">
                {elapsed(job.started)}
              </span>
            </li>
          )
        })}
      </ul>
    </section>
  )
}

interface SessionSheetProps {
  session: SessionRow | null
  onClose: () => void
}

export function SessionSheet({ session, onClose }: SessionSheetProps) {
  const detail = useInfiniteQuery({
    queryKey: ["sessionMessages", session?.serviceKey, session?.id],
    initialPageParam: null as string | null,
    queryFn: ({ pageParam }) =>
      api.sessionMessages({
        serviceKey: session?.serviceKey ?? "",
        sessionId: session?.id ?? "",
        cursor: pageParam ?? undefined,
        limit: PAGE_SIZE,
      }),
    getNextPageParam: (last) => last.cursor ?? undefined,
    enabled: session !== null,
  })

  const jobs = useQuery({
    queryKey: ["sessionJobs", session?.serviceKey, session?.id],
    queryFn: () =>
      api.sessionJobs(session?.serviceKey ?? "", session?.id ?? ""),
    enabled: session !== null,
  })
  // Shells start and stop without touching the cache; the live signal covers them.
  const { refetch: refetchJobs } = jobs
  const onLive = useCallback(() => {
    if (session) void refetchJobs()
  }, [session, refetchJobs])
  useTauriEvent(LIVE_CHANGED_EVENT, onLive)

  const messages = detail.data?.pages.flatMap((page) => page.messages) ?? []
  const churn = session?.churn

  return (
    <Sheet
      open={session !== null}
      onOpenChange={(open) => {
        if (!open) onClose()
      }}
    >
      <SheetContent
        side="right"
        className="flex flex-col gap-0 data-[side=right]:sm:max-w-5xl"
      >
        <SheetHeader className="border-b-[0.5px]">
          <SheetTitle className="pr-8 leading-snug">
            {session?.title || session?.id}
          </SheetTitle>
          <SheetDescription>
            {session && (
              <>
                {formatCost(session.cost)} · {formatTokens(session.tokens)}{" "}
                tokens · {session.serviceName}
                {churn && (
                  <>
                    {" · "}
                    <span className="text-success tabular-nums">
                      +{formatCount(churn.additions)}
                    </span>{" "}
                    <span className="text-destructive tabular-nums">
                      −{formatCount(churn.deletions)}
                    </span>{" "}
                    in {formatCount(churn.files)}{" "}
                    {churn.files === 1 ? "file" : "files"}
                  </>
                )}
              </>
            )}
          </SheetDescription>
        </SheetHeader>
        <div className="flex min-h-0 flex-1 cursor-auto flex-col gap-4 overflow-y-auto p-4 select-text">
          {jobs.data && jobs.data.length > 0 && (
            <RunningJobs jobs={jobs.data} />
          )}
          {detail.isLoading && (
            <div className="flex flex-col gap-3">
              <Skeleton className="h-16 w-full" />
              <Skeleton className="h-24 w-full" />
              <Skeleton className="h-16 w-full" />
            </div>
          )}
          {detail.error && (
            <p className="text-sm text-destructive">{String(detail.error)}</p>
          )}
          {messages.map((message) => (
            <Message key={message.id} message={message} />
          ))}
          {detail.hasNextPage ? (
            <Button
              variant="outline"
              size="sm"
              className="self-center"
              disabled={detail.isFetchingNextPage}
              onClick={() => void detail.fetchNextPage()}
            >
              {detail.isFetchingNextPage ? "Loading…" : "Load more"}
            </Button>
          ) : null}
        </div>
      </SheetContent>
    </Sheet>
  )
}
