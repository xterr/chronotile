import { Download, Moon, RefreshCw, RotateCw, Sun, SunMoon } from "lucide-react"

import { ServicesCard } from "@/components/services-card"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group"
import { useTheme } from "@/components/theme-provider"
import { useUpdater } from "@/hooks/use-updater"
import { useSettings, type HeatmapMetric } from "@/state/settings-context"

const THEMES = [
  { value: "light", label: "Light", icon: Sun },
  { value: "dark", label: "Dark", icon: Moon },
  { value: "system", label: "System", icon: SunMoon },
] as const

export function SettingsPage() {
  const { theme, setTheme } = useTheme()
  const { settings, update } = useSettings()

  return (
    <div className="mx-auto flex w-full max-w-4xl flex-col gap-4">
      <Card>
        <CardHeader>
          <CardTitle>Appearance</CardTitle>
          <CardDescription>
            Theme for the application. You can also press{" "}
            <kbd className="rounded-[4px] border-[0.5px] border-input bg-(--control) px-1 font-mono text-xs shadow-[0_0.5px_0_var(--input)]">
              d
            </kbd>{" "}
            to toggle dark mode.
          </CardDescription>
        </CardHeader>
        <CardContent>
          <ToggleGroup
            variant="outline"
            value={[theme]}
            onValueChange={(value: string[]) => {
              const next = value[0]
              if (next) setTheme(next as typeof theme)
            }}
          >
            {THEMES.map((item) => (
              <ToggleGroupItem key={item.value} value={item.value}>
                <item.icon className="size-3.5" />
                {item.label}
              </ToggleGroupItem>
            ))}
          </ToggleGroup>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle>Preferences</CardTitle>
        </CardHeader>
        <CardContent className="flex flex-col gap-5">
          <div className="flex flex-col gap-2">
            <span className="text-sm font-medium">
              Heatmap intensity metric
            </span>
            <span className="text-xs text-muted-foreground">
              What the yearly calendar heatmap on the Overview page measures.
            </span>
            <ToggleGroup
              variant="outline"
              size="sm"
              value={[settings.heatmapMetric]}
              onValueChange={(value: string[]) => {
                const next = value[0]
                if (next) update({ heatmapMetric: next as HeatmapMetric })
              }}
            >
              <ToggleGroupItem value="cost">Cost</ToggleGroupItem>
              <ToggleGroupItem value="tokens">Tokens</ToggleGroupItem>
            </ToggleGroup>
          </div>

          <div className="flex flex-col gap-2">
            <span className="text-sm font-medium">
              Check for updates on launch
            </span>
            <span className="text-xs text-muted-foreground">
              Contacts GitHub once at startup and only interrupts you when a new
              version exists.
            </span>
            <ToggleGroup
              variant="outline"
              size="sm"
              value={[settings.checkUpdatesOnStartup ? "on" : "off"]}
              onValueChange={(value: string[]) => {
                const next = value[0]
                if (next) update({ checkUpdatesOnStartup: next === "on" })
              }}
            >
              <ToggleGroupItem value="on">On</ToggleGroupItem>
              <ToggleGroupItem value="off">Off</ToggleGroupItem>
            </ToggleGroup>
          </div>
        </CardContent>
      </Card>

      <ServicesCard />

      <UpdatesCard />
    </div>
  )
}

function UpdatesCard() {
  const {
    phase,
    currentVersion,
    updateInfo,
    progress,
    error,
    checkForUpdates,
    downloadAndInstall,
    restart,
  } = useUpdater()
  const busy = phase === "checking" || phase === "downloading"

  return (
    <Card>
      <CardHeader>
        <CardTitle>Updates</CardTitle>
        <CardDescription>
          Chronotile only contacts GitHub when you check for updates.
        </CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-3">
        <div className="flex items-center justify-between gap-3">
          <div className="flex items-center gap-2 text-sm">
            <span className="font-medium">Current version</span>
            <Badge variant="secondary" className="font-mono tabular-nums">
              {currentVersion ?? "unknown"}
            </Badge>
          </div>
          <Button
            variant="outline"
            size="sm"
            disabled={busy || phase === "installed"}
            onClick={checkForUpdates}
          >
            <RefreshCw
              className={phase === "checking" ? "animate-spin" : undefined}
            />
            {phase === "checking" ? "Checking…" : "Check for updates"}
          </Button>
        </div>

        {phase === "upToDate" && (
          <p className="text-xs text-muted-foreground">
            You're running the latest version.
          </p>
        )}

        {(phase === "available" || phase === "downloading") && updateInfo && (
          <div className="flex flex-col gap-3 rounded-md border p-3">
            <div className="flex items-center justify-between gap-3">
              <div className="flex items-center gap-2 text-sm">
                <span className="font-medium">
                  Version {updateInfo.version} is available
                </span>
              </div>
              {phase === "available" && (
                <Button size="sm" onClick={downloadAndInstall}>
                  <Download />
                  Download & install
                </Button>
              )}
            </div>
            {updateInfo.notes && (
              <pre className="max-h-40 overflow-auto text-xs whitespace-pre-wrap text-muted-foreground">
                {updateInfo.notes}
              </pre>
            )}
            {phase === "downloading" && (
              <div className="flex items-center gap-3">
                <div className="h-1.5 flex-1 overflow-hidden rounded-full bg-muted">
                  <div
                    className={
                      progress === null
                        ? "h-full w-1/3 animate-pulse rounded-full bg-primary"
                        : "h-full rounded-full bg-primary transition-all"
                    }
                    style={
                      progress === null
                        ? undefined
                        : { width: `${Math.round(progress * 100)}%` }
                    }
                  />
                </div>
                <span className="text-xs text-muted-foreground tabular-nums">
                  {progress === null
                    ? "Downloading…"
                    : `${Math.round(progress * 100)}%`}
                </span>
              </div>
            )}
          </div>
        )}

        {phase === "installed" && (
          <div className="flex items-center justify-between gap-3 rounded-md border p-3">
            <span className="text-sm font-medium">
              Update installed. Restart to apply.
            </span>
            <Button size="sm" onClick={restart}>
              <RotateCw />
              Restart now
            </Button>
          </div>
        )}

        {error && (
          <p className="cursor-auto text-xs text-destructive select-text">
            {error}
          </p>
        )}
      </CardContent>
    </Card>
  )
}
