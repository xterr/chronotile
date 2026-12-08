import {
  FileCode,
  Activity,
  Bot,
  Cpu,
  FolderGit2,
  LayoutDashboard,
  ListTree,
  Settings,
  ShieldAlert,
  Sparkles,
  Wrench,
} from "lucide-react"

import { Logo } from "@/components/logo"
import { DRAG_REGION, GLASS } from "@/lib/platform"

import {
  Sidebar,
  SidebarContent,
  SidebarFooter,
  SidebarGroup,
  SidebarGroupContent,
  SidebarGroupLabel,
  SidebarHeader,
  SidebarMenu,
  SidebarMenuButton,
  SidebarMenuItem,
} from "@/components/ui/sidebar"

export type Page =
  | "overview"
  | "activity"
  | "models"
  | "agents"
  | "tools"
  | "skills"
  | "projects"
  | "files"
  | "sessions"
  | "reliability"
  | "settings"

const NAV: { page: Page; label: string; icon: typeof LayoutDashboard }[] = [
  { page: "overview", label: "Overview", icon: LayoutDashboard },
  { page: "activity", label: "Activity", icon: Activity },
  { page: "models", label: "Models", icon: Cpu },
  { page: "agents", label: "Agents", icon: Bot },
  { page: "tools", label: "Tools", icon: Wrench },
  { page: "skills", label: "Skills", icon: Sparkles },
  { page: "projects", label: "Projects", icon: FolderGit2 },
  { page: "files", label: "Files", icon: FileCode },
  { page: "sessions", label: "Sessions", icon: ListTree },
  { page: "reliability", label: "Reliability", icon: ShieldAlert },
]

/* Collapsed, the icons sit in the middle of the rail (wider on macOS). */
const RAIL_CENTERED = "group-data-[collapsible=icon]:mx-auto"

interface AppSidebarProps {
  page: Page
  onNavigate: (page: Page) => void
}

export function AppSidebar({ page, onNavigate }: AppSidebarProps) {
  return (
    <Sidebar collapsible="icon" variant={GLASS ? "inset" : "sidebar"}>
      <SidebarHeader
        data-tauri-drag-region={DRAG_REGION}
        className="glass-mac:pt-12"
      >
        <div className="flex items-center gap-2 overflow-hidden px-2 py-1.5 group-data-[collapsible=icon]:justify-center group-data-[collapsible=icon]:px-0">
          <Logo className="size-5 shrink-0" />
          <span className="text-sm font-semibold whitespace-nowrap group-data-[collapsible=icon]:hidden">
            Chronotile
          </span>
        </div>
      </SidebarHeader>
      <SidebarContent>
        <SidebarGroup>
          <SidebarGroupLabel>Dashboard</SidebarGroupLabel>
          <SidebarGroupContent>
            <SidebarMenu>
              {NAV.map((item) => (
                <SidebarMenuItem key={item.page}>
                  <SidebarMenuButton
                    isActive={page === item.page}
                    tooltip={item.label}
                    className={RAIL_CENTERED}
                    onClick={() => onNavigate(item.page)}
                  >
                    <item.icon />
                    <span>{item.label}</span>
                  </SidebarMenuButton>
                </SidebarMenuItem>
              ))}
            </SidebarMenu>
          </SidebarGroupContent>
        </SidebarGroup>
      </SidebarContent>
      <SidebarFooter>
        <SidebarMenu>
          <SidebarMenuItem>
            <SidebarMenuButton
              isActive={page === "settings"}
              tooltip="Settings"
              className={RAIL_CENTERED}
              onClick={() => onNavigate("settings")}
            >
              <Settings />
              <span>Settings</span>
            </SidebarMenuButton>
          </SidebarMenuItem>
        </SidebarMenu>
      </SidebarFooter>
    </Sidebar>
  )
}
