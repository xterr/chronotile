import { useState } from "react"

import { api, type SessionRow } from "@/lib/api"

const CHILD_PAGE = 50

/** Children fetched so far for one expanded session. */
export interface ChildState {
  rows: SessionRow[]
  cursor: string | null
  loading: boolean
  error: string | null
}

const EMPTY: ChildState = { rows: [], cursor: null, loading: false, error: null }

export const sessionKey = (session: SessionRow) =>
  `${session.serviceKey}|${session.id}`

/**
 * Expansion state of the session tree. Children are fetched lazily from the
 * session's own service the first time it is expanded, one page at a time.
 */
export function useSessionChildren() {
  const [expanded, setExpanded] = useState<Set<string>>(new Set())
  const [children, setChildren] = useState<Map<string, ChildState>>(new Map())

  const patch = (key: string, update: (state: ChildState) => ChildState) =>
    setChildren((current) => {
      const next = new Map(current)
      next.set(key, update(next.get(key) ?? EMPTY))
      return next
    })

  const loadMore = async (session: SessionRow, cursor: string | null) => {
    const key = sessionKey(session)
    patch(key, (state) => ({ ...state, loading: true, error: null }))
    try {
      const page = await api.listSessions({
        services: [session.serviceKey],
        parentId: session.id,
        cursor: cursor ?? undefined,
        limit: CHILD_PAGE,
      })
      patch(key, (state) => ({
        rows: [...state.rows, ...page.rows],
        cursor: page.cursor,
        loading: false,
        error: null,
      }))
    } catch (err) {
      patch(key, (state) => ({ ...state, loading: false, error: String(err) }))
    }
  }

  const toggle = (session: SessionRow) => {
    const key = sessionKey(session)
    setExpanded((current) => {
      const next = new Set(current)
      if (!next.delete(key)) next.add(key)
      return next
    })
    if (!expanded.has(key) && !children.has(key)) void loadMore(session, null)
  }

  return { expanded, children, toggle, loadMore }
}
