import { useMemo } from "react"
import { Pie, PieChart } from "recharts"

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
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import { CopyButton } from "@/components/copy-button"
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip"
import { useQuery } from "@tanstack/react-query"
import { api, type ProjectStat } from "@/lib/api"
import {
  chartColor,
  formatCost,
  formatCount,
  formatTokens,
  sumTokens,
} from "@/lib/format"
import { ProjectIcon } from "@/components/project-icon"
import { basename, projectDisplayName } from "@/lib/paths"
import { useDashboard } from "@/state/dashboard-context"

function projectLabel(project: ProjectStat): string {
  return projectDisplayName(project.name, project.canonical) || project.projectId
}

export function ProjectsPage() {
  const { rangeArgs, activeServices } = useDashboard()
  const enabled = activeServices.length > 0
  const projects = useQuery({
    queryKey: ["projectStats", rangeArgs],
    queryFn: () => api.projectStats(rangeArgs),
    enabled,
  })

  const rows = useMemo(() => projects.data ?? [], [projects.data])
  const { config, data } = useMemo(() => {
    const config: ChartConfig = {}
    const data = rows.slice(0, 9).map((project, i) => {
      const name = projectLabel(project)
      config[name] = { label: name, color: chartColor(i) }
      return { name, cost: project.cost, fill: chartColor(i) }
    })
    return { config, data }
  }, [rows])

  return (
    <div className="flex flex-col gap-4">
      <Card>
        <CardHeader>
          <CardTitle>Cost by project</CardTitle>
          <CardDescription>Total spend per project</CardDescription>
        </CardHeader>
        <CardContent>
          <ChartContainer config={config} className="mx-auto h-72 w-full">
            <PieChart>
              <ChartTooltip
                content={
                  <ChartTooltipContent
                    formatter={(value, name) => (
                      <div className="flex w-full items-center justify-between gap-2">
                        <span>{name}</span>
                        <span className="font-mono tabular-nums">
                          {formatCost(Number(value))}
                        </span>
                      </div>
                    )}
                  />
                }
              />
              <Pie
                data={data}
                dataKey="cost"
                nameKey="name"
                innerRadius={55}
                strokeWidth={2}
                {...chartSeriesAnimation}
              />
              <ChartLegend content={<ChartLegendContent nameKey="name" />} />
            </PieChart>
          </ChartContainer>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle>Projects</CardTitle>
        </CardHeader>
        <CardContent>
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>Project</TableHead>
                <TableHead>Path</TableHead>
                <TableHead className="text-right">Cost</TableHead>
                <TableHead className="text-right">Tokens</TableHead>
                <TableHead className="text-right">Steps</TableHead>
                <TableHead className="text-right">Sessions</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {rows.map((project) => (
                <TableRow key={project.projectId}>
                  <TableCell className="font-medium">
                    <div className="flex items-center gap-1.5">
                      <ProjectIcon iconUrl={project.iconUrl} />
                      {projectLabel(project)}
                    </div>
                  </TableCell>
                  <TableCell className="text-muted-foreground">
                    <div className="flex items-center gap-1">
                      <Tooltip>
                        <TooltipTrigger
                          render={<span>{basename(project.canonical)}</span>}
                        />
                        <TooltipContent>{project.canonical}</TooltipContent>
                      </Tooltip>
                      <CopyButton text={project.canonical} />
                    </div>
                  </TableCell>
                  <TableCell className="text-right tabular-nums">
                    {formatCost(project.cost)}
                  </TableCell>
                  <TableCell className="text-right tabular-nums">
                    {formatTokens(sumTokens(project.tokens))}
                  </TableCell>
                  <TableCell className="text-right tabular-nums">
                    {formatCount(project.steps)}
                  </TableCell>
                  <TableCell className="text-right tabular-nums">
                    {formatCount(project.sessions)}
                  </TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        </CardContent>
      </Card>
    </div>
  )
}
