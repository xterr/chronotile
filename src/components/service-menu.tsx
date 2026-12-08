import {
  ChevronDown,
  DatabaseBackup,
  Layers,
  LoaderCircle,
  RefreshCw,
} from "lucide-react"

import { ServiceStatusDot } from "@/components/service-status"
import { Button } from "@/components/ui/button"
import {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip"
import { useGlobalLoading } from "@/hooks/use-global-loading"
import type { Service } from "@/lib/api"
import { formatCount, formatRelativeTime } from "@/lib/format"
import { useDashboard } from "@/state/dashboard-context"

/**
 * The combined view is only as fresh as its stalest service, so the oldest
 * sync wins — and a service that never synced makes the whole set unsynced.
 */
function oldestSync(services: Service[]): number | null {
  let oldest: number | null = null
  for (const service of services) {
    if (service.lastSynced === null) return null
    oldest =
      oldest === null
        ? service.lastSynced
        : Math.min(oldest, service.lastSynced)
  }
  return oldest
}

function serviceDetail(service: Service): string {
  if (service.syncing && service.progress) {
    return `Syncing ${formatCount(service.progress.done)} of ${formatCount(service.progress.total)} sessions…`
  }
  if (service.syncing) return "Syncing…"
  const version = service.version ? ` · v${service.version}` : ""
  return `${formatCount(service.sessions)} sessions${version}`
}

export function ServiceMenu() {
  const {
    services,
    activeServices,
    allServices,
    toggleService,
    selectAllServices,
    refreshData,
    rebuildService,
  } = useDashboard()
  const loading = useGlobalLoading()

  const active = services.filter((service) =>
    activeServices.includes(service.key)
  )
  const single = active.length === 1 ? active[0] : null
  const syncing = active.filter((service) => service.syncing)
  const busy = loading || syncing.length > 0

  const triggerLabel =
    services.length === 0
      ? "No services"
      : allServices && services.length > 1
        ? "All services"
        : (single?.name ?? `${active.length} services`)

  const synced = oldestSync(active)
  const lastSynced = synced
    ? `Last synced ${formatRelativeTime(synced)}`
    : "Not synced yet"

  return (
    <>
      <DropdownMenu>
        <DropdownMenuTrigger
          render={
            <Button variant="outline" size="sm">
              {single ? (
                <ServiceStatusDot service={single} />
              ) : (
                <Layers className="shrink-0 text-muted-foreground" />
              )}
              {triggerLabel}
            </Button>
          }
        />
        <DropdownMenuContent align="end" className="w-80">
          <DropdownMenuGroup>
            <DropdownMenuLabel>OpenCode services</DropdownMenuLabel>
            {services.length > 1 && (
              <DropdownMenuCheckboxItem
                checked={allServices}
                onCheckedChange={() => selectAllServices()}
              >
                <Layers className="text-muted-foreground" />
                <span className="font-medium">All services</span>
              </DropdownMenuCheckboxItem>
            )}
            {services.map((service) => (
              <DropdownMenuCheckboxItem
                key={service.key}
                checked={activeServices.includes(service.key)}
                onCheckedChange={() => toggleService(service.key)}
              >
                <ServiceStatusDot service={service} className="mx-1" />
                <div className="min-w-0 flex-1">
                  <div className="truncate font-medium">
                    {service.name}
                    {service.auto ? " (auto)" : ""}
                  </div>
                  <div className="truncate text-xs text-muted-foreground tabular-nums">
                    {serviceDetail(service)}
                  </div>
                </div>
              </DropdownMenuCheckboxItem>
            ))}
            {services.length === 0 && (
              <div className="px-2 py-1.5 text-xs text-muted-foreground">
                No OpenCode service found. Add one in Settings.
              </div>
            )}
          </DropdownMenuGroup>
        </DropdownMenuContent>
      </DropdownMenu>
      <div className="flex items-center">
        <Tooltip>
          <TooltipTrigger
            render={
              <Button
                variant="ghost"
                size="icon-sm"
                className="rounded-r-none"
                aria-label="Sync now"
                disabled={busy}
                onClick={() => void refreshData()}
              >
                {busy ? (
                  <LoaderCircle className="animate-spin" />
                ) : (
                  <RefreshCw />
                )}
              </Button>
            }
          />
          <TooltipContent>Sync now</TooltipContent>
        </Tooltip>
        <DropdownMenu>
          <DropdownMenuTrigger
            render={
              <Button
                variant="ghost"
                size="icon-sm"
                className="w-4 rounded-l-none [&_svg]:size-3"
                aria-label="Sync options"
                disabled={busy}
              >
                <ChevronDown />
              </Button>
            }
          />
          <DropdownMenuContent align="end" className="w-72">
            <DropdownMenuGroup>
              <DropdownMenuLabel>{lastSynced}</DropdownMenuLabel>
              <DropdownMenuItem onClick={() => void refreshData()}>
                <RefreshCw />
                <div className="flex flex-col">
                  <span>Sync now</span>
                  <span className="text-xs text-muted-foreground">
                    Fetch new and changed sessions only
                  </span>
                </div>
              </DropdownMenuItem>
            </DropdownMenuGroup>
            {active.length > 0 && (
              <>
                <DropdownMenuSeparator />
                <DropdownMenuGroup>
                  <DropdownMenuLabel>
                    Rebuild — discards the cached totals and syncs again
                  </DropdownMenuLabel>
                  {active.map((service) => (
                    <DropdownMenuItem
                      key={service.key}
                      variant="destructive"
                      disabled={service.status !== "online"}
                      onClick={() => void rebuildService(service.key)}
                    >
                      <DatabaseBackup />
                      <div className="flex min-w-0 flex-col">
                        <span className="truncate">Rebuild {service.name}</span>
                        <span className="truncate text-xs opacity-70">
                          {service.status === "online"
                            ? serviceDetail(service)
                            : "Needs the service online"}
                        </span>
                      </div>
                    </DropdownMenuItem>
                  ))}
                </DropdownMenuGroup>
              </>
            )}
          </DropdownMenuContent>
        </DropdownMenu>
      </div>
    </>
  )
}
