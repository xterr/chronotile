import { useState } from "react"
import { open } from "@tauri-apps/plugin-dialog"
import {
  ChevronDown,
  DatabaseBackup,
  FolderPlus,
  Layers,
  LoaderCircle,
  Plus,
  RefreshCw,
  Trash2,
} from "lucide-react"

import { RebuildClaudeCodeDialog } from "@/components/rebuild-claude-code-dialog"
import { SourceKindIcon } from "@/components/source-kind-icon"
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
import type { Profile, SourceStatus } from "@/lib/api"
import { formatBytes, formatRelativeTime } from "@/lib/format"
import { middleTruncatePath } from "@/lib/paths"
import { useDashboard } from "@/state/dashboard-context"

/**
 * The combined view is only as fresh as its stalest source, so the oldest
 * refresh wins — and a source that was never indexed makes the whole set
 * unindexed.
 */
function oldestRefresh(
  paths: string[],
  sources: SourceStatus[] | undefined
): number | null {
  let oldest: number | null = null
  for (const path of paths) {
    const time = sources?.find((source) => source.path === path)?.timeRefreshed
    if (!time) return null
    oldest = oldest === null ? time : Math.min(oldest, time)
  }
  return oldest
}

export function ProfileMenu() {
  const {
    profiles,
    activePaths,
    allSources,
    toggleSource,
    selectAllSources,
    addDatabase,
    removeDatabase,
    cacheStatus,
    refreshData,
    rebuildData,
  } = useDashboard()
  const loading = useGlobalLoading()
  const [error, setError] = useState<string | null>(null)
  const [pendingRebuild, setPendingRebuild] = useState<Profile | null>(null)

  const activeProfiles = profiles.filter((profile) =>
    activePaths.includes(profile.path)
  )
  const single = activeProfiles.length === 1 ? activeProfiles[0] : null
  const building = cacheStatus?.sources.find((source) => source.building)
  const busy = loading || cacheStatus?.refreshing === true

  const triggerLabel =
    profiles.length === 0
      ? "No sources"
      : allSources && profiles.length > 1
        ? "All sources"
        : (single?.name ?? `${activeProfiles.length} sources`)

  const refreshed = oldestRefresh(activePaths, cacheStatus?.sources)
  const lastIndexed = refreshed
    ? `Last indexed ${formatRelativeTime(refreshed)}`
    : "Not indexed yet"

  const addPicked = async (picked: string | string[] | null) => {
    if (typeof picked !== "string") return
    try {
      await addDatabase(picked)
    } catch (err) {
      setError(String(err))
    }
  }

  const pickDatabase = async () => {
    setError(null)
    await addPicked(
      await open({
        multiple: false,
        filters: [{ name: "SQLite database", extensions: ["db", "sqlite"] }],
      })
    )
  }

  const pickClaudeFolder = async () => {
    setError(null)
    await addPicked(await open({ directory: true, multiple: false }))
  }

  // opencode rebuilds are free to run; Claude Code rebuilds drop history the
  // files no longer carry, so they go through a confirmation first.
  const requestRebuild = (profile: Profile) => {
    if (profile.kind === "claude-code") {
      setPendingRebuild(profile)
      return
    }
    void rebuildData(profile.path)
  }

  return (
    <>
      <DropdownMenu>
        <DropdownMenuTrigger
          render={
            <Button variant="outline" size="sm">
              {single ? (
                <SourceKindIcon kind={single.kind} />
              ) : (
                <Layers className="shrink-0 text-muted-foreground" />
              )}
              {triggerLabel}
            </Button>
          }
        />
        <DropdownMenuContent align="end" className="w-96">
          <DropdownMenuGroup>
            <DropdownMenuLabel>Sources</DropdownMenuLabel>
            <DropdownMenuCheckboxItem
              checked={allSources}
              onCheckedChange={() => selectAllSources()}
            >
              <Layers className="text-muted-foreground" />
              <span className="font-medium">All sources</span>
            </DropdownMenuCheckboxItem>
            {profiles.map((profile) => (
              <DropdownMenuCheckboxItem
                key={profile.path}
                checked={activePaths.includes(profile.path)}
                onCheckedChange={() => toggleSource(profile.path)}
              >
                <SourceKindIcon kind={profile.kind} />
                <div className="flex min-w-0 flex-1 items-center justify-between gap-2">
                  <div className="min-w-0">
                    <div className="truncate font-medium">
                      {profile.name}
                      {profile.isDefault ? " (auto)" : ""}
                    </div>
                    <div className="truncate text-xs text-muted-foreground">
                      {profile.sessions.toLocaleString()} sessions ·{" "}
                      {formatBytes(profile.sizeBytes)}
                    </div>
                  </div>
                  {!profile.isDefault && (
                    <Button
                      variant="ghost"
                      size="icon-sm"
                      aria-label={`Remove ${profile.name}`}
                      onClick={(event) => {
                        event.stopPropagation()
                        event.preventDefault()
                        void removeDatabase(profile.path)
                      }}
                    >
                      <Trash2 className="size-3.5" />
                    </Button>
                  )}
                </div>
              </DropdownMenuCheckboxItem>
            ))}
          </DropdownMenuGroup>
          <DropdownMenuSeparator />
          <DropdownMenuItem onClick={() => void pickDatabase()}>
            <Plus />
            Add opencode database…
          </DropdownMenuItem>
          <DropdownMenuItem onClick={() => void pickClaudeFolder()}>
            <FolderPlus />
            Add Claude Code folder…
          </DropdownMenuItem>
          {building && (
            <div className="px-2 py-1.5 text-xs text-muted-foreground">
              Indexing {building.progressRows.toLocaleString()} rows…
            </div>
          )}
          {error && (
            <div className="px-2 py-1.5 text-xs text-destructive">{error}</div>
          )}
        </DropdownMenuContent>
      </DropdownMenu>
      <div className="flex items-center">
        <Tooltip>
          <TooltipTrigger
            render={
              <Button
                variant="outline"
                size="icon-sm"
                className="rounded-r-none"
                aria-label="Refresh data"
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
          <TooltipContent>Refresh data</TooltipContent>
        </Tooltip>
        <DropdownMenu>
          <DropdownMenuTrigger
            render={
              <Button
                variant="outline"
                size="icon-sm"
                className="-ml-px w-5 rounded-l-none [&_svg]:size-3"
                aria-label="Indexing options"
                disabled={busy}
              >
                <ChevronDown />
              </Button>
            }
          />
          <DropdownMenuContent align="end" className="w-72">
            <DropdownMenuGroup>
              <DropdownMenuLabel>{lastIndexed}</DropdownMenuLabel>
              <DropdownMenuItem onClick={() => void refreshData()}>
                <RefreshCw />
                <div className="flex flex-col">
                  <span>Refresh now</span>
                  <span className="text-xs text-muted-foreground">
                    Index new activity only
                  </span>
                </div>
              </DropdownMenuItem>
            </DropdownMenuGroup>
            {activeProfiles.length > 0 && (
              <>
                <DropdownMenuSeparator />
                <DropdownMenuGroup>
                  <DropdownMenuLabel>
                    Rebuild from scratch — discards the cached index
                  </DropdownMenuLabel>
                  {activeProfiles.map((profile) => (
                    <DropdownMenuItem
                      key={profile.path}
                      variant="destructive"
                      onClick={() => requestRebuild(profile)}
                    >
                      <DatabaseBackup />
                      <div className="flex min-w-0 flex-col">
                        <span className="truncate">Rebuild {profile.name}</span>
                        <span className="truncate text-xs opacity-70">
                          {middleTruncatePath(profile.path)}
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
      <RebuildClaudeCodeDialog
        open={pendingRebuild !== null}
        onOpenChange={(next) => {
          if (!next) setPendingRebuild(null)
        }}
        onConfirm={() => {
          const path = pendingRebuild?.path
          setPendingRebuild(null)
          if (path) void rebuildData(path)
        }}
      />
    </>
  )
}
