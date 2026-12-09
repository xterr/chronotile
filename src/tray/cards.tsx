import type { ReactNode } from "react"
import { ArrowDownRight, ArrowUpRight } from "lucide-react"

import type { TraySnapshot } from "@/lib/api"
import { formatCost, formatTokens } from "@/lib/format"
import { cn } from "@/lib/utils"
import { SparkArea } from "@/tray/spark-area"
import { SparkBars } from "@/tray/spark-bars"
import { shortModel } from "@/tray/text"

interface TrayCardProps {
  label: string
  accessory?: ReactNode
  figure: ReactNode
  detail: ReactNode
  chart: ReactNode
  caption: string
  rate: string
}

/* Content on glass is lightly filled, never glass itself; with reduced
   transparency it becomes a solid card. */
function TrayCard({
  label,
  accessory,
  figure,
  detail,
  chart,
  caption,
  rate,
}: TrayCardProps) {
  return (
    <section
      aria-label={label}
      className="flex min-w-0 flex-col rounded-xl bg-foreground/5 p-2.5 reduced-transparency:bg-card"
    >
      <div className="flex h-5 items-center justify-between gap-2">
        <h2 className="text-xs font-medium tracking-micro text-muted-foreground">
          {label}
        </h2>
        {accessory}
      </div>
      <div className="mt-0.5 flex items-baseline gap-1.5 text-2xl leading-7 font-semibold tracking-figure tabular-nums">
        {figure}
      </div>
      <p className="truncate text-xs tracking-micro text-muted-foreground">
        {detail}
      </p>
      <div className="mt-1.5 h-7">{chart}</div>
      <div className="mt-1 flex items-center justify-between gap-2 text-xs tracking-micro text-muted-foreground tabular-nums">
        <span className="truncate">{caption}</span>
        <span className="shrink-0 font-medium text-foreground/80">{rate}</span>
      </div>
    </section>
  )
}

/** Cost change against the same time yesterday: up is red, as on the dashboard. */
function ChangeChip({
  today,
  yesterday,
}: {
  today: number
  yesterday: number
}) {
  const change = (today - yesterday) / yesterday
  const up = change > 0
  const Arrow = up ? ArrowUpRight : ArrowDownRight
  return (
    <span
      className={cn(
        "inline-flex h-5 items-center gap-0.5 rounded-full px-1.5 text-xs font-medium tabular-nums",
        up
          ? "bg-destructive/10 text-destructive"
          : "bg-success/10 text-success dark:bg-success/15"
      )}
    >
      <Arrow className="size-3" />
      {Math.abs(change * 100).toFixed(0)}%
    </span>
  )
}

export function TodayCard({ today }: { today: TraySnapshot["today"] }) {
  const hour = new Date().getHours()
  const compared = today.costSameTimeYesterday > 0
  return (
    <TrayCard
      label="Today"
      accessory={
        compared && (
          <ChangeChip
            today={today.cost}
            yesterday={today.costSameTimeYesterday}
          />
        )
      }
      figure={formatCost(today.cost)}
      detail={
        compared
          ? "vs. this time yesterday"
          : `${formatTokens(today.tokens)} tokens`
      }
      chart={
        <SparkBars values={today.hourly} current={hour} className="h-full" />
      }
      caption="this hour"
      rate={formatCost(today.hourly[hour])}
    />
  )
}

export function NowCard({ now }: { now: TraySnapshot["now"] }) {
  const lead = now.running[0]
  const live = now.runningCount > 0
  return (
    <TrayCard
      label="Now"
      accessory={live && <LiveDot />}
      figure={
        live ? (
          <>
            {now.runningCount}
            <span className="text-xs font-medium tracking-normal text-muted-foreground">
              running
            </span>
          </>
        ) : (
          <span className="text-muted-foreground">Idle</span>
        )
      }
      detail={
        now.waitingCount > 0 ? (
          <span className="font-medium text-warning">
            {now.waitingCount} waiting for you
          </span>
        ) : lead ? (
          [lead.agent, lead.model && shortModel(lead.model)]
            .filter(Boolean)
            .join(" · ")
        ) : (
          "last 15 minutes"
        )
      }
      chart={<SparkArea values={now.generatedPerMinute} className="h-full" />}
      caption="generated tok/min"
      rate={formatTokens(now.generatedPerMinute.at(-1) ?? 0)}
    />
  )
}

/* A soft halo breathes out of the dot while something runs; with reduced
   motion only the solid dot remains. */
function LiveDot() {
  return (
    <span aria-hidden className="relative mr-1 flex size-2">
      <span className="absolute inset-0 rounded-full bg-success/60 motion-safe:animate-ping" />
      <span className="relative size-2 rounded-full bg-success" />
    </span>
  )
}
