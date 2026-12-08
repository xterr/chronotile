import { CalendarRange } from "lucide-react"
import type { DateRange } from "react-day-picker"

import { Button } from "@/components/ui/button"
import { SegmentThumb } from "@/components/segment-thumb"
import { ToolbarCapsule, ToolbarDivider } from "@/components/toolbar-capsule"
import { Calendar } from "@/components/ui/calendar"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group"
import { cn } from "@/lib/utils"
import { useDashboard, type RangePreset } from "@/state/dashboard-context"

const PRESETS: { value: RangePreset; label: string }[] = [
  { value: "7d", label: "7d" },
  { value: "30d", label: "30d" },
  { value: "90d", label: "90d" },
  { value: "mtd", label: "MTD" },
  { value: "all", label: "All" },
]

/**
 * Local calendar date, not UTC: `toISOString` would shift the day for anyone
 * east or west of Greenwich, selecting a range off by one from what was clicked.
 */
function toISODate(date: Date): string {
  const month = `${date.getMonth() + 1}`.padStart(2, "0")
  const day = `${date.getDate()}`.padStart(2, "0")
  return `${date.getFullYear()}-${month}-${day}`
}

function fromISODate(value: string | null): Date | undefined {
  if (!value) return undefined
  const [year, month, day] = value.split("-").map(Number)
  if (!year || !month || !day) return undefined
  return new Date(year, month - 1, day)
}

/* The presets and Custom are segments of one muted track: the sliding thumb
   carries the selection, so the segments themselves stay transparent. */
const SEGMENT =
  "relative h-6 rounded-[calc(var(--btn-radius)-2px)] bg-transparent text-(--seg-fg) tabular-nums hover:bg-transparent hover:text-foreground active:bg-transparent aria-expanded:bg-transparent aria-expanded:text-foreground aria-pressed:bg-transparent aria-pressed:text-foreground data-segment-active:text-foreground"

function shortDate(value: string | null): string {
  const date = fromISODate(value)
  return date
    ? date.toLocaleDateString("en-US", { month: "short", day: "numeric" })
    : "…"
}

export function RangePicker() {
  const { range, setRange, customFrom, customTo, setCustomRange } =
    useDashboard()

  const selected: DateRange | undefined = customFrom
    ? { from: fromISODate(customFrom), to: fromISODate(customTo) }
    : undefined

  const onSelect = (next: DateRange | undefined) => {
    if (!next?.from) {
      setCustomRange(null, null)
      return
    }
    setCustomRange(toISODate(next.from), next.to ? toISODate(next.to) : null)
    setRange("custom")
  }

  return (
    <ToolbarCapsule className="relative rounded-(--btn-radius) bg-(--seg-track) p-0.5 shadow-(--seg-track-shadow)">
      <SegmentThumb activeKey={range} />
      <ToggleGroup
        variant="default"
        size="sm"
        className="gap-0"
        value={[range]}
        onValueChange={(value: string[]) => {
          const next = value[0]
          if (next) setRange(next as RangePreset)
        }}
      >
        {PRESETS.map((preset) => (
          <ToggleGroupItem
            key={preset.value}
            value={preset.value}
            className={cn(SEGMENT, "min-w-10 px-2.25")}
          >
            {preset.label}
          </ToggleGroupItem>
        ))}
      </ToggleGroup>
      <ToolbarDivider className="mx-0.5 h-3" />

      <DropdownMenu>
        <DropdownMenuTrigger
          render={
            <Button
              variant="ghost"
              size="sm"
              aria-label="Custom date range"
              data-segment-active={range === "custom" || undefined}
              className={cn(SEGMENT, "border-0 pr-2.5 pl-2")}
            >
              <CalendarRange />
              {range === "custom" && customFrom
                ? `${shortDate(customFrom)} – ${shortDate(customTo)}`
                : "Custom"}
            </Button>
          }
        />
        <DropdownMenuContent align="end" className="w-auto p-0">
          <Calendar
            mode="range"
            numberOfMonths={2}
            defaultMonth={fromISODate(customFrom)}
            selected={selected}
            onSelect={onSelect}
            disabled={{ after: new Date() }}
            autoFocus
          />
          <div className="flex justify-end border-t p-2">
            <Button
              variant="ghost"
              size="sm"
              disabled={!customFrom && !customTo}
              onClick={() => {
                setCustomRange(null, null)
                setRange("30d")
              }}
            >
              Clear
            </Button>
          </div>
        </DropdownMenuContent>
      </DropdownMenu>
    </ToolbarCapsule>
  )
}
