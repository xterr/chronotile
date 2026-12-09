import { useState } from "react"

import { AppSidebar, type Page } from "@/components/app-sidebar"
import { ProjectPicker } from "@/components/project-picker"
import { RangePicker } from "@/components/range-picker"
import { ServiceMenu } from "@/components/service-menu"
import { SessionSheet } from "@/components/session-sheet"
import { ToolbarCapsule, ToolbarDivider } from "@/components/toolbar-capsule"
import { UpdatePrompt } from "@/components/update-prompt"
import {
  SidebarInset,
  SidebarProvider,
  SidebarTrigger,
} from "@/components/ui/sidebar"
import { TooltipProvider } from "@/components/ui/tooltip"
import { useTauriEvent } from "@/hooks/use-tauri-event"
import { OPEN_PAGE_EVENT, OPEN_SESSION_EVENT, type SessionRow } from "@/lib/api"
import { DRAG_REGION, GLASS } from "@/lib/platform"
import { ActivityPage } from "@/pages/activity"
import { AgentsPage } from "@/pages/agents"
import { ModelsPage } from "@/pages/models"
import { OverviewPage } from "@/pages/overview"
import { ProjectsPage } from "@/pages/projects"
import { FilesPage } from "@/pages/files"
import { ReliabilityPage } from "@/pages/reliability"
import { SessionsPage } from "@/pages/sessions"
import { SettingsPage } from "@/pages/settings"
import { SkillsPage } from "@/pages/skills"
import { ToolsPage } from "@/pages/tools"
import { useDashboard } from "@/state/dashboard-context"
import { DashboardProvider } from "@/state/dashboard"
import { SettingsProvider } from "@/state/settings"

const PAGES: Record<Page, { title: string; component: () => React.ReactNode }> =
  {
    overview: { title: "Overview", component: OverviewPage },
    activity: { title: "Activity", component: ActivityPage },
    models: { title: "Models", component: ModelsPage },
    agents: { title: "Agents", component: AgentsPage },
    tools: { title: "Tools", component: ToolsPage },
    skills: { title: "Skills", component: SkillsPage },
    projects: { title: "Projects", component: ProjectsPage },
    sessions: { title: "Sessions", component: SessionsPage },
    files: { title: "Files", component: FilesPage },
    reliability: { title: "Reliability", component: ReliabilityPage },
    settings: { title: "Settings", component: SettingsPage },
  }

/* The overlay traffic lights sit in the sidebar's top-left padding; the icon
   rail widens so they still clear the content panel when collapsed. */
const SIDEBAR_STYLE =
  GLASS === "mac"
    ? ({ "--sidebar-width-icon": "4.5rem" } as React.CSSProperties)
    : undefined

function Shell() {
  const [page, setPage] = useState<Page>("overview")
  const [scrolled, setScrolled] = useState(false)
  const { services, loadingServices } = useDashboard()
  // The tray's "Show more" opens a page here.
  useTauriEvent<Page>(OPEN_PAGE_EVENT, setPage)
  /* Analytics read the local cache, so they stay useful while a service is
     offline. Only a setup with nothing running and nothing cached is empty. */
  const empty =
    !loadingServices &&
    !services.some(
      (service) => service.status === "online" || service.sessions > 0
    )
  const Current = PAGES[page].component

  return (
    <SidebarProvider style={SIDEBAR_STYLE}>
      <AppSidebar page={page} onNavigate={setPage} />
      <SidebarInset className="h-svh overflow-hidden glass:h-[calc(100svh-1rem)] glass:glass-panel">
        <header
          data-slot="app-header"
          data-scrolled={scrolled || undefined}
          data-tauri-drag-region={DRAG_REGION}
          className="absolute inset-x-0 top-0 z-20 flex h-14 items-center gap-2 border-b border-transparent bg-background px-4 transition-[background-color,border-color,box-shadow] duration-200 ease-out data-scrolled:border-border supports-backdrop-filter:bg-background/72 supports-backdrop-filter:backdrop-blur-xl supports-backdrop-filter:backdrop-saturate-150 supports-backdrop-filter:data-scrolled:bg-background/80 glass:scroll-edge glass:border-b-0 glass:bg-transparent glass:backdrop-filter-none"
        >
          <SidebarTrigger />
          <h1 className="ml-1 text-base font-semibold">{PAGES[page].title}</h1>
          <div className="ml-auto flex items-center gap-2">
            <ProjectPicker />
            <RangePicker />
            <ToolbarDivider />
            <ToolbarCapsule className="gap-1">
              <ServiceMenu />
            </ToolbarCapsule>
          </div>
        </header>
        <main
          onScroll={(event) => setScrolled(event.currentTarget.scrollTop > 0)}
          className="min-h-0 flex-1 overflow-auto p-4 pt-18"
        >
          {page === "settings" ? (
            <Current />
          ) : empty ? (
            <EmptyState message="No OpenCode service is running. Start OpenCode and Chronotile connects automatically." />
          ) : (
            <Current />
          )}
        </main>
      </SidebarInset>
    </SidebarProvider>
  )
}

function EmptyState({ message }: { message: string }) {
  return (
    <div className="flex h-full items-center justify-center">
      <p className="max-w-sm text-center text-sm text-muted-foreground">
        {message}
      </p>
    </div>
  )
}

/** Opens the transcript of a session clicked in the tray popover. */
function TraySession() {
  const [session, setSession] = useState<SessionRow | null>(null)
  useTauriEvent<SessionRow>(OPEN_SESSION_EVENT, setSession)
  return <SessionSheet session={session} onClose={() => setSession(null)} />
}

export function App() {
  return (
    <SettingsProvider>
      <DashboardProvider>
        <TooltipProvider delay={100} closeDelay={0}>
          <Shell />
          <UpdatePrompt />
          <TraySession />
        </TooltipProvider>
      </DashboardProvider>
    </SettingsProvider>
  )
}

export default App
