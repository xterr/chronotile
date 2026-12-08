import { useMemo } from "react"
import { Bar, BarChart, CartesianGrid, XAxis, YAxis } from "recharts"

import { PunchCard } from "@/components/punch-card"
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import {
  ChartContainer,
  ChartTooltip,
  ChartTooltipContent,
  chartSeriesAnimation,
  type ChartConfig,
} from "@/components/ui/chart"
import { useQuery } from "@tanstack/react-query"
import { api } from "@/lib/api"
import { useDashboard } from "@/state/dashboard-context"

const activityConfig = {
  steps: { label: "Steps", color: "var(--chart-1)" },
  sessions: { label: "Sessions", color: "var(--chart-2)" },
} satisfies ChartConfig

export function ActivityPage() {
  const { rangeArgs, activeServices } = useDashboard()
  const enabled = activeServices.length > 0
  const daily = useQuery({
    queryKey: ["dailySeries", rangeArgs],
    queryFn: () => api.dailySeries(rangeArgs),
    enabled,
  })
  const hourly = useQuery({
    queryKey: ["hourlyActivity", rangeArgs],
    queryFn: () => api.hourlyActivity(rangeArgs),
    enabled,
  })

  const rows = useMemo(
    () =>
      (daily.data ?? []).map((d) => ({
        date: d.date,
        steps: d.steps,
        sessions: d.sessions,
      })),
    [daily.data]
  )

  return (
    <div className="flex flex-col gap-4">
      <Card>
        <CardHeader>
          <CardTitle>Steps & sessions per day</CardTitle>
          <CardDescription>
            Assistant steps and distinct sessions
          </CardDescription>
        </CardHeader>
        <CardContent>
          <ChartContainer config={activityConfig} className="h-72 w-full">
            <BarChart data={rows} accessibilityLayer>
              <CartesianGrid vertical={false} />
              <XAxis
                dataKey="date"
                tickLine={false}
                axisLine={false}
                tickMargin={8}
                tickFormatter={(value: string) => value.slice(5)}
              />
              {/* Sessions run two orders of magnitude below steps, so they get
                  their own scale instead of flattening against the steps axis. */}
              <YAxis
                yAxisId="steps"
                tickLine={false}
                axisLine={false}
                width={40}
              />
              <YAxis
                yAxisId="sessions"
                orientation="right"
                tickLine={false}
                axisLine={false}
                width={32}
                allowDecimals={false}
              />
              <ChartTooltip content={<ChartTooltipContent />} />
              <Bar
                yAxisId="steps"
                dataKey="steps"
                fill="var(--color-steps)"
                radius={2}
                {...chartSeriesAnimation}
              />
              <Bar
                yAxisId="sessions"
                dataKey="sessions"
                fill="var(--color-sessions)"
                radius={2}
                {...chartSeriesAnimation}
              />
            </BarChart>
          </ChartContainer>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle>Working hours</CardTitle>
          <CardDescription>Assistant steps by weekday and hour</CardDescription>
        </CardHeader>
        <CardContent>
          <PunchCard cells={hourly.data ?? []} />
        </CardContent>
      </Card>
    </div>
  )
}
