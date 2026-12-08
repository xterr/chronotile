import {
  useCallback,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from "react"
import { useQuery, useQueryClient } from "@tanstack/react-query"

import { useDayAnchor } from "@/hooks/use-day-anchor"
import { useTauriEvent } from "@/hooks/use-tauri-event"
import {
  DATA_CHANGED_EVENT,
  SERVICES_CHANGED_EVENT,
  api,
  type AddServiceArgs,
  type ProjectOption,
  type RangeArgs,
  type Service,
} from "@/lib/api"
import { customBounds, presetStart } from "@/lib/range"
import { DashboardContext, type RangePreset } from "@/state/dashboard-context"
import { loadSettings, useSettings } from "@/state/settings-context"

const SERVICES_KEY = "services"
const EMPTY_SERVICES: Service[] = []
const EMPTY_PROJECTS: ProjectOption[] = []

export function DashboardProvider({ children }: { children: ReactNode }) {
  const queryClient = useQueryClient()
  const { update: updateSettings } = useSettings()
  const anchor = useDayAnchor()
  const [selection, setSelection] = useState<string[] | null>(
    () => loadSettings().activeServices
  )
  const [range, setRangeState] = useState<RangePreset>(
    () => loadSettings().defaultRange
  )
  const [customFrom, setCustomFrom] = useState<string | null>(
    () => loadSettings().customFrom
  )
  const [customTo, setCustomTo] = useState<string | null>(
    () => loadSettings().customTo
  )
  const [selectedProject, setSelectedProject] = useState<string | null>(null)

  const servicesQuery = useQuery({
    queryKey: [SERVICES_KEY],
    queryFn: () => api.listServices(),
  })
  const services = servicesQuery.data ?? EMPTY_SERVICES
  const loadingServices = servicesQuery.isPending
  const { refetch: refetchServices } = servicesQuery

  /* A stored selection can name services that have since been removed; what is
     left of it applies, and an empty remainder falls back to every service. */
  const activeServices = useMemo(() => {
    const known = services.map((service) => service.key)
    const picked = selection?.filter((key) => known.includes(key)) ?? []
    return picked.length > 0 ? picked : known
  }, [services, selection])
  const allServices = activeServices.length === services.length

  const { data: projectOptions = EMPTY_PROJECTS } = useQuery({
    queryKey: ["projects", activeServices],
    queryFn: () => api.listProjects(activeServices),
    enabled: activeServices.length > 0,
  })

  /* The backend pushes changes instead of being polled: a status change only
     touches the service list, a sync only touches cached data. */
  const invalidateData = useCallback(
    () =>
      queryClient.invalidateQueries({
        predicate: (query) => query.queryKey[0] !== SERVICES_KEY,
      }),
    [queryClient]
  )
  const onServicesChanged = useCallback(() => {
    void refetchServices()
  }, [refetchServices])
  const onDataChanged = useCallback(() => {
    void invalidateData()
  }, [invalidateData])
  useTauriEvent(SERVICES_CHANGED_EVENT, onServicesChanged)
  useTauriEvent(DATA_CHANGED_EVENT, onDataChanged)

  useEffect(() => {
    if (loadingServices) return
    updateSettings({ activeServices: selection })
  }, [selection, loadingServices, updateSettings])

  const setRange = useCallback(
    (next: RangePreset) => {
      setRangeState(next)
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

  const refreshData = useCallback(async () => {
    await api.refresh()
    await refetchServices()
  }, [refetchServices])

  const rebuildService = useCallback(
    async (key: string) => {
      await api.rebuildService(key)
      await Promise.all([refetchServices(), invalidateData()])
    },
    [refetchServices, invalidateData]
  )

  const selectAllServices = useCallback(() => {
    setSelection(null)
    setSelectedProject(null)
  }, [])

  /* The last selected service cannot be deselected: an empty selection would
     silently mean "everything" again. Selecting every service stores null, so
     services discovered later join the combined view automatically. */
  const toggleService = useCallback(
    (key: string) => {
      const next = activeServices.includes(key)
        ? activeServices.filter((k) => k !== key)
        : [...activeServices, key]
      if (next.length === 0) return
      setSelection(next.length === services.length ? null : next)
      setSelectedProject(null)
    },
    [services, activeServices]
  )

  const selectProject = useCallback((project: string | null) => {
    setSelectedProject(project)
  }, [])

  const addService = useCallback(
    async (args: AddServiceArgs) => {
      const added = await api.addService(args)
      await refetchServices()
      setSelection((current) => (current ? [...current, added.key] : current))
    },
    [refetchServices]
  )

  const removeService = useCallback(
    async (key: string) => {
      await api.removeService(key)
      setSelection((current) => current?.filter((k) => k !== key) ?? null)
      await Promise.all([refetchServices(), invalidateData()])
    },
    [refetchServices, invalidateData]
  )

  const rangeArgs = useMemo<RangeArgs>(() => {
    const args: RangeArgs = { services: activeServices }
    if (range === "custom") {
      const { from, to } = customBounds(customFrom, customTo)
      if (from !== null) args.from = from
      if (to !== null) args.to = to
    } else if (range !== "all") {
      args.from = presetStart(range, anchor)
    }
    if (selectedProject) {
      args.project = selectedProject
    }
    return args
  }, [activeServices, range, anchor, selectedProject, customFrom, customTo])

  const value = useMemo(
    () => ({
      services,
      activeServices,
      allServices,
      range,
      rangeArgs,
      anchor,
      loadingServices,
      projectOptions,
      selectedProject,
      customFrom,
      customTo,
      setRange,
      setCustomRange,
      toggleService,
      selectAllServices,
      selectProject,
      addService,
      removeService,
      refreshData,
      rebuildService,
    }),
    [
      services,
      activeServices,
      allServices,
      range,
      rangeArgs,
      anchor,
      loadingServices,
      projectOptions,
      selectedProject,
      customFrom,
      customTo,
      setRange,
      setCustomRange,
      toggleService,
      selectAllServices,
      selectProject,
      addService,
      removeService,
      refreshData,
      rebuildService,
    ]
  )

  return (
    <DashboardContext.Provider value={value}>
      {children}
    </DashboardContext.Provider>
  )
}
