import { useMemo } from "react"
import { Pie, PieChart } from "recharts"

import { OutcomesCard } from "@/components/outcomes-card"
import { StatCard } from "@/components/stat-card"
import { Badge } from "@/components/ui/badge"
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import {
  ChartContainer,
  ChartLegend,
  ChartLegendContent,
  ChartTooltip,
  ChartTooltipContent,
  chartSeriesAnimation,
  type ChartConfig,
} from "@/components/ui/chart"
import { useQuery } from "@tanstack/react-query"
import { api } from "@/lib/api"
import {
  chartColor,
  formatCount,
  formatDuration,
  formatPercent,
} from "@/lib/format"
import { useDashboard } from "@/state/dashboard-context"

export function ReliabilityPage() {
  const { rangeArgs, activeServices } = useDashboard()
  const enabled = activeServices.length > 0
  const report = useQuery({
    queryKey: ["reliability", rangeArgs],
    queryFn: () => api.reliability(rangeArgs),
    enabled,
  })
  const overview = useQuery({
    queryKey: ["overview", rangeArgs],
    queryFn: () => api.overview(rangeArgs),
    enabled,
  })
  const context = useQuery({
    queryKey: ["contextHealth", rangeArgs],
    queryFn: () => api.contextHealth(rangeArgs),
    enabled,
  })
  const details = useQuery({
    queryKey: ["errorDetails", rangeArgs],
    queryFn: () => api.errorDetails(rangeArgs),
    enabled,
  })
  const attention = useQuery({
    queryKey: ["attentionStats", rangeArgs],
    queryFn: () => api.attentionStats(rangeArgs),
    enabled,
  })
  const asks = attention.data
    ? attention.data.permissions + attention.data.questions
    : 0

  const data = report.data
  const totalErrors = data?.errors.reduce((sum, e) => sum + e.count, 0) ?? 0
  const errorRate =
    overview.data && overview.data.steps > 0
      ? (totalErrors / overview.data.steps) * 100
      : null

  const { config, chartData } = useMemo(() => {
    const config: ChartConfig = {}
    const chartData = (data?.errors ?? []).map((error, i) => {
      config[error.name] = { label: error.name, color: chartColor(i) }
      return { name: error.name, count: error.count, fill: chartColor(i) }
    })
    return { config, chartData }
  }, [data?.errors])

  return (
    <div className="flex flex-col gap-4">
      <div className="grid grid-cols-2 gap-3 md:grid-cols-3 xl:grid-cols-6">
        <StatCard
          label="Errored steps"
          value={data ? formatCount(totalErrors) : null}
        />
        <StatCard
          label="Error rate"
          value={errorRate !== null ? `${errorRate.toFixed(2)}%` : null}
          hint="of assistant steps"
        />
        <StatCard
          label="Auto compactions"
          value={data ? formatCount(data.compactionsAuto) : null}
        />
        <StatCard
          label="Manual compactions"
          value={data ? formatCount(data.compactionsManual) : null}
        />
        <StatCard
          label="Failed compactions"
          value={data ? formatCount(data.compactionsFailed) : null}
        />
        <StatCard
          label="Retries"
          value={data ? formatCount(data.retries) : null}
        />
      </div>

      <div className="grid gap-4 xl:grid-cols-2">
        <Card>
          <CardHeader>
            <CardTitle>Error breakdown</CardTitle>
            <CardDescription>Assistant step errors by type</CardDescription>
          </CardHeader>
          <CardContent>
            {chartData.length === 0 ? (
              <p className="py-12 text-center text-sm text-muted-foreground">
                No errors in the selected range.
              </p>
            ) : (
              <ChartContainer config={config} className="mx-auto h-72 w-full">
                <PieChart>
                  <ChartTooltip content={<ChartTooltipContent />} />
                  <Pie
                    data={chartData}
                    dataKey="count"
                    nameKey="name"
                    innerRadius={55}
                    strokeWidth={2}
                    {...chartSeriesAnimation}
                  />
                  <ChartLegend content={<ChartLegendContent nameKey="name" />} />
                </PieChart>
              </ChartContainer>
            )}
          </CardContent>
        </Card>
        {data ? <OutcomesCard outcomes={data.outcomes} /> : null}
      </div>
      {context.data && context.data.steps > 0 ? (
        <Card>
          <CardHeader>
            <CardTitle>Context window pressure</CardTitle>
            <CardDescription>
              How full each step's prompt was against its model's limit, in
              the selected range
            </CardDescription>
          </CardHeader>
          <CardContent className="flex flex-col gap-3">
            <div className="grid grid-cols-2 gap-3 md:grid-cols-4">
              <StatCard
                label="Median prompt"
                value={formatPercent(context.data.p50)}
                hint="of the window"
              />
              <StatCard
                label="p95 prompt"
                value={formatPercent(context.data.p95)}
                hint="1 in 20 is larger"
              />
              <StatCard
                label="Largest prompt"
                value={formatPercent(context.data.max)}
              />
              <StatCard
                label={`Above ${formatPercent(context.data.nearLimitFraction)}`}
                value={formatCount(context.data.nearLimit)}
                hint="steps at risk of context rot"
              />
            </div>
            <span className="text-xs text-muted-foreground">
              Accuracy tends to fall off well before a model's advertised limit,
              so prompts above {formatPercent(context.data.nearLimitFraction)}{" "}
              are worth trimming or compacting rather than left to run.
            </span>
          </CardContent>
        </Card>
      ) : null}
      {details.data && details.data.length > 0 ? (
        <Card>
      {attention.data && asks > 0 ? (
        <Card>
          <CardHeader>
            <CardTitle>Waiting on you</CardTitle>
            <CardDescription>
              Permission requests and questions, and how long a reply took.
              Recorded live while Chronotile runs.
            </CardDescription>
          </CardHeader>
          <CardContent className="flex flex-col gap-3">
            <div className="grid grid-cols-2 gap-3 md:grid-cols-4">
              <StatCard
                label="Permission requests"
                value={formatCount(attention.data.permissions)}
                hint={
                  attention.data.permissions > 0
                    ? `${formatCount(attention.data.rejected)} rejected · ${formatCount(attention.data.always)} always`
                    : undefined
                }
              />
              <StatCard
                label="Questions"
                value={formatCount(attention.data.questions)}
                hint={
                  attention.data.cancelled > 0
                    ? `${formatCount(attention.data.cancelled)} dismissed`
                    : undefined
                }
              />
              <StatCard
                label="Median reply"
                value={
                  attention.data.p50WaitMs !== null
                    ? formatDuration(attention.data.p50WaitMs)
                    : "—"
                }
              />
              <StatCard
                label="p90 reply"
                value={
                  attention.data.p90WaitMs !== null
                    ? formatDuration(attention.data.p90WaitMs)
                    : "—"
                }
                hint="1 in 10 waited longer"
              />
            </div>
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>Project</TableHead>
                  <TableHead className="text-right">Permissions</TableHead>
                  <TableHead className="text-right">Questions</TableHead>
                  <TableHead className="text-right">Median reply</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {attention.data.projects.slice(0, 25).map((project) => (
                  <TableRow key={project.projectId}>
                    <TableCell className="font-medium">
                      {project.name}
                    </TableCell>
                    <TableCell className="text-right tabular-nums">
                      {formatCount(project.permissions)}
                    </TableCell>
                    <TableCell className="text-right tabular-nums">
                      {formatCount(project.questions)}
                    </TableCell>
                    <TableCell className="text-right tabular-nums">
                      {project.p50WaitMs !== null
                        ? formatDuration(project.p50WaitMs)
                        : "—"}
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          </CardContent>
        </Card>
      ) : null}
          <CardHeader>
            <CardTitle>What actually failed</CardTitle>
            <CardDescription>
              Most frequent failures, with the message OpenCode recorded
            </CardDescription>
          </CardHeader>
          <CardContent>
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead className="w-28">Scope</TableHead>
                  <TableHead className="w-44">Name</TableHead>
                  <TableHead>Message</TableHead>
                  <TableHead className="text-right">Count</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {details.data.slice(0, 25).map((detail, index) => (
                  <TableRow key={index}>
                    <TableCell>
                      <Badge variant="outline">{detail.scope}</Badge>
                    </TableCell>
                    <TableCell className="font-medium">{detail.name}</TableCell>
                    <TableCell className="text-muted-foreground">
                      <span className="line-clamp-2 font-mono text-xs">
                        {detail.message || "—"}
                      </span>
                    </TableCell>
                    <TableCell className="text-right tabular-nums">
                      {formatCount(detail.count)}
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          </CardContent>
        </Card>
      ) : null}
    </div>
  )
}
