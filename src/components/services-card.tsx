import { useState } from "react"
import { open } from "@tauri-apps/plugin-dialog"
import { DatabaseBackup, FilePlus, Globe, Trash2 } from "lucide-react"

import { AddRemoteServiceDialog } from "@/components/add-remote-service-dialog"
import { ServiceStatusBadge } from "@/components/service-status"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip"
import type { Service } from "@/lib/api"
import { formatCount, formatRelativeTime } from "@/lib/format"
import { middleTruncatePath } from "@/lib/paths"
import { useDashboard } from "@/state/dashboard-context"

function SyncCell({ service }: { service: Service }) {
  if (service.syncing) {
    const progress = service.progress
    const fraction =
      progress && progress.total > 0 ? progress.done / progress.total : null
    return (
      <div className="flex items-center justify-end gap-2">
        <div className="h-1.5 w-12 overflow-hidden rounded-full bg-muted">
          <div
            className={
              fraction === null
                ? "h-full w-1/3 animate-pulse rounded-full bg-primary"
                : "h-full rounded-full bg-primary transition-[width] duration-250 ease-out"
            }
            style={
              fraction === null
                ? undefined
                : { width: `${Math.round(fraction * 100)}%` }
            }
          />
        </div>
        <span className="text-xs text-muted-foreground tabular-nums">
          {progress
            ? `${formatCount(progress.done)}/${formatCount(progress.total)}`
            : "Syncing…"}
        </span>
      </div>
    )
  }
  return (
    <>{service.lastSynced ? formatRelativeTime(service.lastSynced) : "—"}</>
  )
}

export function ServicesCard() {
  const { services, addService, removeService, rebuildService } = useDashboard()
  const [error, setError] = useState<string | null>(null)
  const [remoteOpen, setRemoteOpen] = useState(false)

  const run = async (action: () => Promise<void>) => {
    setError(null)
    try {
      await action()
    } catch (err) {
      setError(String(err))
    }
  }

  const pickRegistration = async () => {
    const picked = await open({
      multiple: false,
      filters: [{ name: "OpenCode registration file", extensions: ["json"] }],
    })
    if (typeof picked === "string")
      await run(() => addService({ path: picked }))
  }

  return (
    <Card>
      <CardHeader>
        <CardTitle>OpenCode services</CardTitle>
        <CardDescription>
          The default service and every ocp profile are detected automatically.
          Add a registration file or a remote service to include another one.
          Offline services keep their synced history.
        </CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-3">
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead>Name</TableHead>
              <TableHead>Location</TableHead>
              <TableHead>Status</TableHead>
              <TableHead>Version</TableHead>
              <TableHead className="text-right">Sessions</TableHead>
              <TableHead className="text-right">Last synced</TableHead>
              <TableHead className="w-18" />
            </TableRow>
          </TableHeader>
          <TableBody>
            {services.map((service) => (
              <TableRow key={service.key}>
                <TableCell className="font-medium">
                  <div className="flex items-center gap-1.5">
                    <span className="truncate">{service.name}</span>
                    {service.auto && <Badge variant="secondary">auto</Badge>}
                  </div>
                  <span className="text-xs font-normal text-muted-foreground">
                    {service.kind === "local" ? "Local" : "Remote"}
                  </span>
                </TableCell>
                <TableCell className="max-w-56 text-muted-foreground">
                  <Tooltip>
                    <TooltipTrigger
                      render={
                        <span className="block truncate">
                          {middleTruncatePath(service.location)}
                        </span>
                      }
                    />
                    <TooltipContent className="max-w-xl break-all">
                      {service.location}
                    </TooltipContent>
                  </Tooltip>
                </TableCell>
                <TableCell>
                  <ServiceStatusBadge service={service} />
                </TableCell>
                <TableCell className="font-mono text-xs text-muted-foreground tabular-nums">
                  {service.version ?? "—"}
                </TableCell>
                <TableCell className="text-right tabular-nums">
                  {formatCount(service.sessions)}
                </TableCell>
                <TableCell className="text-right tabular-nums">
                  <SyncCell service={service} />
                </TableCell>
                <TableCell>
                  <div className="flex justify-end gap-0.5">
                    <Tooltip>
                      <TooltipTrigger
                        render={
                          <Button
                            variant="ghost"
                            size="icon-sm"
                            aria-label={`Rebuild ${service.name}`}
                            disabled={
                              service.status !== "online" || service.syncing
                            }
                            onClick={() =>
                              void run(() => rebuildService(service.key))
                            }
                          >
                            <DatabaseBackup className="size-3.5" />
                          </Button>
                        }
                      />
                      <TooltipContent>
                        Discard cached totals and sync again
                      </TooltipContent>
                    </Tooltip>
                    {!service.auto && (
                      <Button
                        variant="ghost"
                        size="icon-sm"
                        aria-label={`Remove ${service.name}`}
                        onClick={() =>
                          void run(() => removeService(service.key))
                        }
                      >
                        <Trash2 className="size-3.5" />
                      </Button>
                    )}
                  </div>
                </TableCell>
              </TableRow>
            ))}
            {services.length === 0 && (
              <TableRow>
                <TableCell
                  colSpan={7}
                  className="py-6 text-center text-sm text-muted-foreground"
                >
                  No OpenCode service found yet.
                </TableCell>
              </TableRow>
            )}
          </TableBody>
        </Table>
        <div className="flex flex-wrap items-center gap-2">
          <Button
            variant="outline"
            size="sm"
            onClick={() => void pickRegistration()}
          >
            <FilePlus />
            Add registration file…
          </Button>
          <Button
            variant="outline"
            size="sm"
            onClick={() => setRemoteOpen(true)}
          >
            <Globe />
            Add remote service
          </Button>
        </div>
        {error && (
          <p className="cursor-auto text-xs text-destructive select-text">
            {error}
          </p>
        )}
      </CardContent>
      <AddRemoteServiceDialog open={remoteOpen} onOpenChange={setRemoteOpen} />
    </Card>
  )
}
