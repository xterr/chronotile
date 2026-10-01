import { useMemo } from "react"

import { Button } from "@/components/ui/button"
import {
  Combobox,
  ComboboxContent,
  ComboboxEmpty,
  ComboboxInput,
  ComboboxItem,
  ComboboxList,
  ComboboxTrigger,
  ComboboxValue,
} from "@/components/ui/combobox"
import { ProjectKindIcon } from "@/components/project-kind-icon"
import { projectDisplayName } from "@/lib/paths"
import { useDashboard } from "@/state/dashboard-context"

interface ProjectEntry {
  id: string | null
  label: string
  directory: boolean
}

export function ProjectPicker() {
  const { projectOptions, selectedProject, selectProject } = useDashboard()

  const items = useMemo<ProjectEntry[]>(
    () => [
      { id: null, label: "All projects", directory: false },
      ...projectOptions.map((option) => ({
        id: option.projectId,
        label: projectDisplayName(option.name, option.worktree),
        directory: option.isDirectory,
      })),
    ],
    [projectOptions]
  )

  const value = items.find((item) => item.id === selectedProject) ?? items[0]

  return (
    <Combobox
      items={items}
      value={value}
      onValueChange={(next: ProjectEntry | null) => {
        selectProject(next?.id ?? null)
      }}
      itemToStringLabel={(item: ProjectEntry) => item.label}
    >
      <ComboboxTrigger
        render={
          <Button
            variant="outline"
            size="sm"
            className="w-44 justify-between font-normal"
          />
        }
      >
        <span className="flex min-w-0 items-center gap-1.5">
          {value.id !== null && (
            <ProjectKindIcon directory={value.directory} />
          )}
          <span className="truncate">
            <ComboboxValue />
          </span>
        </span>
      </ComboboxTrigger>
      <ComboboxContent className="w-auto max-w-96 min-w-(--anchor-width)">
        <ComboboxInput showTrigger={false} placeholder="Search projects…" />
        <ComboboxEmpty>No projects found.</ComboboxEmpty>
        <ComboboxList>
          {(item: ProjectEntry) => (
            <ComboboxItem key={item.id ?? "__all__"} value={item}>
              {item.id === null ? (
                <span aria-hidden className="size-4 shrink-0" />
              ) : (
                <ProjectKindIcon directory={item.directory} />
              )}
              <span className="whitespace-nowrap">{item.label}</span>
            </ComboboxItem>
          )}
        </ComboboxList>
      </ComboboxContent>
    </Combobox>
  )
}
