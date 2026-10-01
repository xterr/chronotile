import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react"
import { useQuery, useQueryClient } from "@tanstack/react-query"

import {
  api,
  type Profile,
  type ProjectOption,
  type RangeArgs,
} from "@/lib/api"
import { DashboardContext, type RangePreset } from "@/state/dashboard-context"
import { loadSettings, useSettings } from "@/state/settings-context"

const STATUS_POLL_MS = 5000
const STATUS_KEY = "cacheStatus"
const PROFILES_KEY = "profiles"
const SHELL_KEYS = new Set<string>([STATUS_KEY, PROFILES_KEY])
const EMPTY_PROFILES: Profile[] = []
const EMPTY_PROJECTS: ProjectOption[] = []

const RANGE_DAYS: Record<Exclude<RangePreset, "all" | "mtd" | "custom">, number> = {
  "7d": 7,
  "30d": 30,
  "90d": 90,
}

/** Parses a yyyy-mm-dd input as local midnight, matching the day-grain facts. */
function parseDay(value: string, endOfDay = false): number | null {
  const [year, month, day] = value.split("-").map(Number)
  if (!year || !month || !day) return null
  const at = new Date(year, month - 1, day)
  if (endOfDay) at.setHours(23, 59, 59, 999)
  return at.getTime()
}

function rangeStart(
  range: Exclude<RangePreset, "all" | "custom">,
  anchor: number
): number {
  if (range === "mtd") {
    const start = new Date(anchor)
    start.setDate(1)
    start.setHours(0, 0, 0, 0)
    return start.getTime()
  }
  return anchor - RANGE_DAYS[range] * 86_400_000
}

/* Facts are day-grain, so the anchor is too. A stable anchor keeps query keys
   identical while the range is toggled back and forth; freshness comes from
   explicit invalidation on a new ingest, not from a moving key. */
function dayStart(now: number): number {
  const day = new Date(now)
  day.setHours(0, 0, 0, 0)
  return day.getTime()
}

export function DashboardProvider({ children }: { children: ReactNode }) {
  const queryClient = useQueryClient()
  const { update: updateSettings } = useSettings()
  const [selection, setSelection] = useState<string[] | null>(
    () => loadSettings().activeSources
  )
  const [range, setRangeState] = useState<RangePreset>(
    () => loadSettings().defaultRange
  )
  const [anchor, setAnchor] = useState(() => dayStart(Date.now()))
  const [customFrom, setCustomFrom] = useState<string | null>(
    () => loadSettings().customFrom
  )
  const [customTo, setCustomTo] = useState<string | null>(
    () => loadSettings().customTo
  )
  const [selectedProject, setSelectedProject] = useState<string | null>(null)
  const lastEpoch = useRef<number | null>(null)

  const profilesQuery = useQuery({
    queryKey: [PROFILES_KEY],
    queryFn: () => api.listProfiles(),
  })
  const profiles = useMemo(
    () => profilesQuery.data ?? EMPTY_PROFILES,
    [profilesQuery.data]
  )
  const loadingProfiles = profilesQuery.isPending

  /* A stored selection can name sources that have since been removed; what is
     left of it applies, and an empty remainder falls back to every source. */
  const activePaths = useMemo(() => {
    const known = profiles.map((p) => p.path)
    const picked = selection?.filter((path) => known.includes(path)) ?? []
    return picked.length > 0 ? picked : known
  }, [profiles, selection])
  const allSources = activePaths.length === profiles.length

  const { data: cacheStatus = null } = useQuery({
    queryKey: [STATUS_KEY],
    queryFn: () => api.cacheStatus(),
    refetchInterval: STATUS_POLL_MS,
    staleTime: 0,
  })

  const { data: projectOptions = EMPTY_PROJECTS } = useQuery({
    queryKey: ["projects", activePaths],
    queryFn: () => api.listProjects(activePaths),
    enabled: activePaths.length > 0,
  })

  /* An ingest only changes rollup data. The status poll must not invalidate
     itself, and the database registry only changes when the user edits it. */
  const invalidateData = useCallback(
    () =>
      queryClient.invalidateQueries({
        predicate: (query) => !SHELL_KEYS.has(String(query.queryKey[0])),
      }),
    [queryClient]
  )

  const setRange = useCallback(
    (next: RangePreset) => {
      setRangeState(next)
      setAnchor(dayStart(Date.now()))
      updateSettings({ defaultRange: next })
    },
    [updateSettings]
  )

  const setCustomRange = useCallback(
    (from: string | null, to: string | null) => {
      setCustomFrom(from)
      setCustomTo(to)
      updateSettings({ customFrom: from, customTo: to })
    },
    [updateSettings]
  )

  const refreshProfiles = useCallback(async () => {
    await profilesQuery.refetch()
  }, [profilesQuery])

  useEffect(() => {
    if (loadingProfiles) return
    updateSettings({ activeSources: selection })
  }, [selection, loadingProfiles, updateSettings])

  const ingestEpoch = cacheStatus?.ingestEpoch ?? null
  useEffect(() => {
    if (ingestEpoch === null) return
    if (lastEpoch.current !== null && ingestEpoch !== lastEpoch.current) {
      void invalidateData()
    }
    lastEpoch.current = ingestEpoch
  }, [ingestEpoch, invalidateData])

  const refreshData = useCallback(async () => {
    const status = await api.refreshCache()
    lastEpoch.current = status.ingestEpoch
    queryClient.setQueryData([STATUS_KEY], status)
    await invalidateData()
  }, [queryClient, invalidateData])

  const rebuildData = useCallback(
    async (path: string) => {
      const status = await api.rebuildCache(path)
      lastEpoch.current = status.ingestEpoch
      queryClient.setQueryData([STATUS_KEY], status)
      await invalidateData()
    },
    [queryClient, invalidateData]
  )

  const selectPath = useCallback((path: string) => {
    setSelection([path])
    setSelectedProject(null)
  }, [])

  const selectAllSources = useCallback(() => {
    setSelection(null)
    setSelectedProject(null)
  }, [])

  /* The last selected source cannot be deselected: an empty selection would
     silently mean "everything" again. Selecting every source stores null, so
     sources added later join the combined view automatically. */
  const toggleSource = useCallback(
    (path: string) => {
      const known = profiles.map((p) => p.path)
      const next = activePaths.includes(path)
        ? activePaths.filter((p) => p !== path)
        : [...activePaths, path]
      if (next.length === 0) return
      setSelection(next.length === known.length ? null : next)
      setSelectedProject(null)
    },
    [profiles, activePaths]
  )

  const selectProject = useCallback((project: string | null) => {
    setSelectedProject(project)
  }, [])

  const addDatabase = useCallback(
    async (path: string) => {
      const added = await api.addDatabase(path)
      await refreshProfiles()
      setSelection((current) => (current ? [...current, added.path] : current))
    },
    [refreshProfiles]
  )

  const removeDatabase = useCallback(
    async (path: string) => {
      await api.removeDatabase(path)
      setSelection((current) => current?.filter((p) => p !== path) ?? null)
      await refreshProfiles()
    },
    [refreshProfiles]
  )

  const rangeArgs = useMemo<RangeArgs>(() => {
    const args: RangeArgs = { dbPaths: activePaths }
    if (range === "custom") {
      const from = customFrom ? parseDay(customFrom) : null
      const to = customTo ? parseDay(customTo, true) : null
      if (from !== null) args.from = from
      if (to !== null) args.to = to
    } else if (range !== "all") {
      args.from = rangeStart(range, anchor)
    }
    if (selectedProject) {
      args.project = selectedProject
    }
    return args
  }, [activePaths, range, anchor, selectedProject, customFrom, customTo])

  const value = useMemo(
    () => ({
      profiles,
      activePaths,
      allSources,
      range,
      rangeArgs,
      anchor,
      loadingProfiles,
      cacheStatus,
      projectOptions,
      selectedProject,
      customFrom,
      customTo,
      setRange,
      setCustomRange,
      selectPath,
      toggleSource,
      selectAllSources,
      selectProject,
      addDatabase,
      removeDatabase,
      refreshProfiles,
      refreshData,
      rebuildData,
    }),
    [
      profiles,
      activePaths,
      allSources,
      range,
      rangeArgs,
      anchor,
      loadingProfiles,
      cacheStatus,
      projectOptions,
      selectedProject,
      customFrom,
      customTo,
      setRange,
      setCustomRange,
      selectPath,
      toggleSource,
      selectAllSources,
      selectProject,
      addDatabase,
      removeDatabase,
      refreshProfiles,
      refreshData,
      rebuildData,
    ]
  )

  return (
    <DashboardContext.Provider value={value}>
      {children}
    </DashboardContext.Provider>
  )
}
