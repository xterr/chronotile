import { Badge } from "@/components/ui/badge"
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip"
import type { Service, ServiceStatus } from "@/lib/api"
import { cn } from "@/lib/utils"

const LABELS: Record<ServiceStatus, string> = {
  online: "Online",
  offline: "Offline",
  unauthorized: "Unauthorized",
  incompatible: "Incompatible",
}

const DOT_TONES: Record<ServiceStatus, string> = {
  online: "bg-primary",
  offline: "bg-muted-foreground/40",
  unauthorized: "bg-warning",
  incompatible: "bg-warning",
}

const BADGE_TONES: Record<ServiceStatus, string> = {
  online: "bg-primary/10 text-primary",
  offline: "bg-muted text-muted-foreground",
  unauthorized: "bg-warning/15 text-warning",
  incompatible: "bg-warning/15 text-warning",
}

function explain(service: Service): string {
  switch (service.status) {
    case "online":
      return service.syncing ? "Connected and syncing." : "Connected."
    case "offline":
      return "Not running. Start OpenCode and Chronotile connects automatically; cached history stays available."
    case "unauthorized":
      return "The service rejected the password. Re-add it with its current password."
    case "incompatible":
      return `Chronotile needs OpenCode 2.x; this service reports ${service.version ?? "an unknown version"}.`
  }
}

/** A status dot with the explanation on hover. */
export function ServiceStatusDot({
  service,
  className,
}: {
  service: Service
  className?: string
}) {
  return (
    <Tooltip>
      <TooltipTrigger
        render={
          <span
            role="img"
            aria-label={LABELS[service.status]}
            className={cn(
              "inline-block size-2 shrink-0 rounded-full",
              DOT_TONES[service.status],
              service.syncing && "animate-pulse",
              className
            )}
          />
        }
      />
      <TooltipContent>{explain(service)}</TooltipContent>
    </Tooltip>
  )
}

/** The status as a labelled badge, explained on hover. */
export function ServiceStatusBadge({ service }: { service: Service }) {
  return (
    <Tooltip>
      <TooltipTrigger
        render={
          <Badge className={cn("gap-1.5", BADGE_TONES[service.status])}>
            <span
              aria-hidden
              className={cn(
                "size-1.5 rounded-full",
                DOT_TONES[service.status]
              )}
            />
            {LABELS[service.status]}
          </Badge>
        }
      />
      <TooltipContent>{explain(service)}</TooltipContent>
    </Tooltip>
  )
}
