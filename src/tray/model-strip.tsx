import type { TraySnapshot } from "@/lib/api"
import { chartColor, formatPercent, formatTokens } from "@/lib/format"
import { shortModel } from "@/tray/text"

interface ModelStripProps {
  models: TraySnapshot["models"]
  tokens: number
}

/** Today's spend split by model: one stacked bar and the top two named. */
export function ModelStrip({ models, tokens }: ModelStripProps) {
  const total = models.reduce((sum, model) => sum + model.cost, 0)
  if (total <= 0) return null
  const share = (cost: number) => formatPercent(cost / total)

  return (
    <section aria-label="Models today" className="flex flex-col gap-1.5 px-1">
      <div className="flex h-1.5 gap-0.5 overflow-hidden rounded-full">
        {models.map((model, index) => (
          <span
            key={model.key}
            className="h-full min-w-0.5 first:rounded-l-full last:rounded-r-full"
            style={{
              flexGrow: model.cost,
              flexBasis: 0,
              backgroundColor: chartColor(index),
            }}
          />
        ))}
      </div>
      <div className="flex items-center gap-2 text-2xs tracking-micro text-muted-foreground">
        <p className="flex min-w-0 items-center gap-2">
          {models.slice(0, 2).map((model, index) => (
            <span key={model.key} className="flex min-w-0 items-center gap-1">
              <span
                aria-hidden
                className="size-1.5 shrink-0 rounded-full"
                style={{ backgroundColor: chartColor(index) }}
              />
              <span className="truncate text-foreground/80">
                {shortModel(model.key)}
              </span>
              <span className="tabular-nums">{share(model.cost)}</span>
            </span>
          ))}
        </p>
        <span className="ml-auto shrink-0 tabular-nums">
          {formatTokens(tokens)} tokens
        </span>
      </div>
    </section>
  )
}
