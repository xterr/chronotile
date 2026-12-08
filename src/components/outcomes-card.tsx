import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import type { ReliabilityReport } from "@/lib/api"
import { formatCount, formatPercent } from "@/lib/format"
import { cn } from "@/lib/utils"

type Outcomes = ReliabilityReport["outcomes"]

const OUTCOMES: { key: keyof Outcomes; label: string; tone: string }[] = [
  { key: "succeeded", label: "Succeeded", tone: "bg-success" },
  { key: "failed", label: "Failed", tone: "bg-destructive" },
  { key: "interrupted", label: "Interrupted", tone: "bg-warning" },
]

/** How turns ended, as a proportion bar with counts. */
export function OutcomesCard({ outcomes }: { outcomes: Outcomes }) {
  const total = outcomes.succeeded + outcomes.failed + outcomes.interrupted
  return (
    <Card>
      <CardHeader>
        <CardTitle>Turn outcomes</CardTitle>
        <CardDescription>
          How each turn ended: finished, failed with an error, or stopped before
          it finished
        </CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-3">
        {total === 0 ? (
          <p className="py-6 text-center text-sm text-muted-foreground">
            No finished turns in the selected range.
          </p>
        ) : (
          <>
            <div className="flex h-2 w-full gap-0.5 overflow-hidden rounded-full bg-muted">
              {OUTCOMES.map((outcome) =>
                outcomes[outcome.key] > 0 ? (
                  <div
                    key={outcome.key}
                    className={cn("h-full", outcome.tone)}
                    style={{ flexGrow: outcomes[outcome.key] }}
                  />
                ) : null
              )}
            </div>
            <div className="grid grid-cols-3 gap-3">
              {OUTCOMES.map((outcome) => (
                <div key={outcome.key} className="flex flex-col gap-0.5">
                  <span className="flex items-center gap-1.5 text-xs text-muted-foreground">
                    <span
                      aria-hidden
                      className={cn("size-2 rounded-xs", outcome.tone)}
                    />
                    {outcome.label}
                  </span>
                  <span className="text-lg font-semibold tracking-figure tabular-nums">
                    {formatCount(outcomes[outcome.key])}
                    <span className="ml-1.5 text-xs font-normal text-muted-foreground">
                      {formatPercent(outcomes[outcome.key] / total)}
                    </span>
                  </span>
                </div>
              ))}
            </div>
          </>
        )}
      </CardContent>
    </Card>
  )
}
