import { useEffect, useMemo, useState } from "react"
import { useQuery } from "@tanstack/react-query"

import { SessionsBrowser } from "@/components/sessions-browser"
import { StatCard } from "@/components/stat-card"
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import { Input } from "@/components/ui/input"
import { api } from "@/lib/api"
import { formatCost, formatCount } from "@/lib/format"
import { useDashboard } from "@/state/dashboard-context"

const SEARCH_DEBOUNCE_MS = 250

export function SessionsPage() {
  const { rangeArgs, services, activeServices } = useDashboard()
  const [search, setSearch] = useState("")
  const [query, setQuery] = useState("")

  // Session lists are never cached, so only running services can be browsed.
  const onlineServices = useMemo(
    () =>
      services
        .filter(
          (service) =>
            service.status === "online" && activeServices.includes(service.key)
        )
        .map((service) => service.key),
    [services, activeServices]
  )

  useEffect(() => {
    const timer = setTimeout(() => setQuery(search), SEARCH_DEBOUNCE_MS)
    return () => clearTimeout(timer)
  }, [search])

  const costs = useQuery({
    queryKey: ["sessionCosts", rangeArgs],
    queryFn: () => api.sessionCosts(rangeArgs),
    enabled: activeServices.length > 0,
  })

  return (
    <div className="flex flex-col gap-4">
      <div className="grid grid-cols-2 gap-3 md:grid-cols-4">
        <StatCard
          label="Sessions"
          value={costs.data ? formatCount(costs.data.sessions) : null}
        />
        <StatCard
          label="Median session"
          value={costs.data ? formatCost(costs.data.p50) : null}
          hint="half cost less than this"
        />
        <StatCard
          label="p95 session"
          value={costs.data ? formatCost(costs.data.p95) : null}
          hint="1 in 20 costs more"
        />
        <StatCard
          label="Most expensive"
          value={costs.data ? formatCost(costs.data.max) : null}
        />
      </div>
      <Card>
        <CardHeader>
          <CardTitle>Sessions</CardTitle>
          <CardDescription>
            Conversations with their subagents nested underneath, read live
            from OpenCode
          </CardDescription>
          <div className="flex items-center gap-2 pt-2">
            <Input
              placeholder="Search sessions by title…"
              value={search}
              onChange={(event) => setSearch(event.target.value)}
              className="max-w-sm"
            />
          </div>
        </CardHeader>
        {onlineServices.length > 0 ? (
          <SessionsBrowser
            key={`${onlineServices.join("|")}|${rangeArgs.from ?? ""}|${rangeArgs.project ?? ""}|${query}`}
            services={onlineServices}
            from={rangeArgs.from}
            project={rangeArgs.project}
            query={query}
            showService={activeServices.length > 1}
          />
        ) : (
          <CardContent>
            <p className="py-8 text-center text-sm text-muted-foreground">
              No OpenCode service is running. Start OpenCode and Chronotile
              connects automatically.
            </p>
          </CardContent>
        )}
      </Card>
    </div>
  )
}
