import { createContext, useContext } from "react"

import type {
  AddServiceArgs,
  ProjectOption,
  RangeArgs,
  Service,
} from "@/lib/api"

export type RangePreset = "7d" | "30d" | "90d" | "mtd" | "all" | "custom"

export interface DashboardState {
  services: Service[]
  /** Service keys every query reads; all of them unless the user narrowed it. */
  activeServices: string[]
  /** True when every service is selected. */
  allServices: boolean
  range: RangePreset
  rangeArgs: RangeArgs
  /** Local midnight of today; refreshed on focus and when the date changes. */
  anchor: number
  loadingServices: boolean
  projectOptions: ProjectOption[]
  selectedProject: string | null
  customFrom: string | null
  customTo: string | null
  setRange: (range: RangePreset) => void
  setCustomRange: (from: string | null, to: string | null) => void
  toggleService: (key: string) => void
  selectAllServices: () => void
  selectProject: (project: string | null) => void
  addService: (args: AddServiceArgs) => Promise<void>
  removeService: (key: string) => Promise<void>
  refreshData: () => Promise<void>
  rebuildService: (key: string) => Promise<void>
}

export const DashboardContext = createContext<DashboardState | null>(null)

export function useDashboard(): DashboardState {
  const ctx = useContext(DashboardContext)
  if (!ctx)
    throw new Error("useDashboard must be used within DashboardProvider")
  return ctx
}
