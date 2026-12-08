import {
  useCallback,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
} from "react"
import { useInfiniteQuery } from "@tanstack/react-query"
import { LoaderCircle } from "lucide-react"

import { SessionSheet } from "@/components/session-sheet"
import {
  SESSION_COLUMNS,
  SESSION_INDENT,
  SessionTableRow,
} from "@/components/session-row"
import { Button } from "@/components/ui/button"
import { CardContent } from "@/components/ui/card"
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import {
  sessionKey,
  useSessionChildren,
  type ChildState,
} from "@/hooks/use-session-children"
import { api, type SessionRow } from "@/lib/api"
import { formatCount } from "@/lib/format"

const ROOT_PAGE = 50

type FlatRow =
  | { kind: "session"; session: SessionRow; depth: number }
  | { kind: "more"; parent: SessionRow; depth: number; state: ChildState }

interface SessionsBrowserProps {
  /** Online, selected service keys; the list is fetched live from them. */
  services: string[]
  from: number | undefined
  project: string | undefined
  query: string
  showService: boolean
}

export function SessionsBrowser(props: SessionsBrowserProps) {
  const { services, from, project, query } = props
  const { expanded, children, toggle, loadMore } = useSessionChildren()
  const [openSession, setOpenSession] = useState<SessionRow | null>(null)
  const [focus, setFocus] = useState(0)
  const rowRefs = useRef<(HTMLTableRowElement | null)[]>([])
  const searching = query.trim().length > 0

  const roots = useInfiniteQuery({
    queryKey: ["sessions", services, from, project, query],
    queryFn: ({ pageParam }) =>
      api.listSessions({
        services,
        from,
        project,
        search: searching ? query.trim() : undefined,
        cursor: pageParam ?? undefined,
        limit: ROOT_PAGE,
      }),
    initialPageParam: null as string | null,
    getNextPageParam: (last) => last.cursor ?? undefined,
  })
  const rows = useMemo(
    () => roots.data?.pages.flatMap((page) => page.rows) ?? [],
    [roots.data]
  )
  const loading = roots.isFetching

  const flat = useMemo(() => {
    const out: FlatRow[] = []
    const walk = (list: SessionRow[], depth: number) => {
      for (const session of list) {
        out.push({ kind: "session", session, depth })
        const key = sessionKey(session)
        const state = children.get(key)
        if (searching || !expanded.has(key) || !state) continue
        walk(state.rows, depth + 1)
        if (state.cursor !== null || state.loading || state.error !== null) {
          out.push({ kind: "more", parent: session, depth: depth + 1, state })
        }
      }
    }
    walk(rows, 0)
    return out
  }, [rows, expanded, children, searching])

  const move = useCallback(
    (start: number, direction: number) => {
      let index = start
      while (index >= 0 && index < flat.length && flat[index].kind !== "session") {
        index += direction
      }
      if (index < 0 || index >= flat.length) return
      setFocus(index)
      rowRefs.current[index]?.focus()
    },
    [flat]
  )

  const onKeyDown = (event: KeyboardEvent, index: number) => {
    const item = flat[index]
    if (item.kind !== "session") return
    const session = item.session
    const isOpen = expanded.has(sessionKey(session))
    switch (event.key) {
      case "ArrowDown":
        event.preventDefault()
        move(index + 1, 1)
        break
      case "ArrowUp":
        event.preventDefault()
        move(index - 1, -1)
        break
      case "ArrowRight":
        event.preventDefault()
        if (!searching && session.childCount > 0 && !isOpen) toggle(session)
        else move(index + 1, 1)
        break
      case "ArrowLeft": {
        event.preventDefault()
        if (isOpen) {
          toggle(session)
          break
        }
        for (let i = index - 1; i >= 0; i--) {
          const candidate = flat[i]
          if (candidate.kind === "session" && candidate.depth < item.depth) {
            move(i, -1)
            break
          }
        }
        break
      }
      case "Enter":
      case " ":
        event.preventDefault()
        setOpenSession(session)
        break
    }
  }

  return (
    <CardContent>
      <div className="flex items-center gap-2 pb-2 text-sm text-muted-foreground">
        <span>
          {formatCount(rows.length)} {searching ? "matching sessions" : "conversations"}
        </span>
        {searching && <span>· flat list while searching</span>}
        {loading && <LoaderCircle className="size-3.5 animate-spin" />}
      </div>
      <Table>
        <TableHeader>
          <TableRow>
            <TableHead>Title</TableHead>
            <TableHead>Project</TableHead>
            <TableHead>Agent</TableHead>
            <TableHead>Model</TableHead>
            <TableHead>Outcome</TableHead>
            <TableHead className="text-right">Cost</TableHead>
            <TableHead className="text-right">Tokens</TableHead>
            <TableHead className="text-right">Updated</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {flat.map((item, index) =>
            item.kind === "more" ? (
              <TableRow key={`more-${sessionKey(item.parent)}`}>
                <TableCell colSpan={SESSION_COLUMNS}>
                  <div
                    className="flex items-center gap-2 text-xs text-muted-foreground"
                    style={{ paddingLeft: item.depth * SESSION_INDENT + 28 }}
                  >
                    {item.state.loading ? (
                      <LoaderCircle className="size-3.5 animate-spin" />
                    ) : item.state.error !== null ? (
                      <span className="text-destructive">{item.state.error}</span>
                    ) : (
                      <Button
                        variant="ghost"
                        size="sm"
                        onClick={() => void loadMore(item.parent, item.state.cursor)}
                      >
                        Show more subagents
                      </Button>
                    )}
                  </div>
                </TableCell>
              </TableRow>
            ) : (
              <SessionTableRow
                key={sessionKey(item.session)}
                session={item.session}
                depth={item.depth}
                expanded={expanded.has(sessionKey(item.session))}
                expandable={!searching}
                showService={props.showService}
                focused={index === focus}
                rowRef={(element) => {
                  rowRefs.current[index] = element
                }}
                onToggle={() => toggle(item.session)}
                onOpen={() => setOpenSession(item.session)}
                onFocus={() => setFocus(index)}
                onKeyDown={(event) => onKeyDown(event, index)}
              />
            )
          )}
          {flat.length === 0 && !loading && (
            <TableRow>
              <TableCell
                colSpan={SESSION_COLUMNS}
                className="py-8 text-center text-sm text-muted-foreground"
              >
                {roots.error
                  ? String(roots.error)
                  : searching
                    ? "No sessions match your search."
                    : "No sessions in the selected range."}
              </TableCell>
            </TableRow>
          )}
        </TableBody>
      </Table>
      {roots.hasNextPage && (
        <div className="flex justify-center pt-4">
          <Button
            variant="outline"
            size="sm"
            disabled={loading}
            onClick={() => void roots.fetchNextPage()}
          >
            {loading ? <LoaderCircle className="animate-spin" /> : null}
            Load more
          </Button>
        </div>
      )}
      <SessionSheet session={openSession} onClose={() => setOpenSession(null)} />
    </CardContent>
  )
}
