import { ArrowUpRight } from "lucide-react"

import { Button } from "@/components/ui/button"
import type { ServiceStatus, TraySnapshot } from "@/lib/api"
import { cn } from "@/lib/utils"

/* Mirrors the dashboard's ServiceStatusDot tones and labels. */
const STATUS: Record<ServiceStatus, { label: string; tone: string }> = {
  online: { label: "Online", tone: "bg-success" },
  offline: { label: "Offline", tone: "bg-muted-foreground/40" },
  unauthorized: { label: "Unauthorized", tone: "bg-warning" },
  incompatible: { label: "Incompatible", tone: "bg-warning" },
}

interface TrayFooterProps {
  services: TraySnapshot["services"]
  onOpenApp: () => void
}

export function TrayFooter({ services, onOpenApp }: TrayFooterProps) {
  const online = services.filter((service) => service.status === "online")
  const summary =
    services.length === 1
      ? services[0].name
      : `${online.length} of ${services.length} online`

  return (
    <footer className="flex items-center gap-2 pl-1">
      <ul aria-label="Services" className="flex items-center gap-1.5">
        {services.map((service) => (
          <li
            key={service.key}
            title={`${service.name}: ${STATUS[service.status].label}`}
            aria-label={`${service.name}: ${STATUS[service.status].label}`}
            className={cn("size-2 rounded-full", STATUS[service.status].tone)}
          />
        ))}
      </ul>
      {services.length > 0 && (
        <span className="truncate text-xs tracking-micro text-muted-foreground">
          {summary}
        </span>
      )}
      <Button
        variant="ghost"
        size="sm"
        onClick={onOpenApp}
        className="ml-auto gap-1 bg-foreground/5 text-[0.8rem] tracking-normal text-foreground hover:bg-foreground/10 active:bg-foreground/10 dark:hover:bg-foreground/10 [&_svg]:[stroke-width:2]"
      >
        Open Chronotile
        <ArrowUpRight data-icon="inline-end" />
      </Button>
    </footer>
  )
}
