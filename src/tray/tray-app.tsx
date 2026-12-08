import { emitTo } from "@tauri-apps/api/event"
import { getCurrentWindow } from "@tauri-apps/api/window"

import { OPEN_SESSION_EVENT, api, type SessionRow } from "@/lib/api"
import { NowCard, TodayCard } from "@/tray/cards"
import { ModelStrip } from "@/tray/model-strip"
import { RunningList } from "@/tray/running-list"
import { TrayFooter } from "@/tray/tray-footer"
import { useTraySnapshot } from "@/tray/use-tray-snapshot"

async function openApp(session?: SessionRow): Promise<void> {
  try {
    await api.showMainWindow()
    if (session) await emitTo("main", OPEN_SESSION_EVENT, session)
  } finally {
    await getCurrentWindow().hide()
  }
}

export function TrayApp() {
  const snapshot = useTraySnapshot()
  // The first snapshot arrives within a frame or two of the window opening;
  // an empty glass for that instant beats a flash of skeletons.
  if (!snapshot) return null

  return (
    <main className="flex h-full flex-col gap-2.5 p-3 text-foreground">
      <div className="grid grid-cols-2 gap-2.5">
        <TodayCard today={snapshot.today} />
        <NowCard now={snapshot.now} />
      </div>
      <ModelStrip models={snapshot.models} tokens={snapshot.today.tokens} />
      <RunningList
        sessions={snapshot.now.running}
        onOpen={(session) => void openApp(session)}
      />
      <div className="mt-auto">
        <TrayFooter
          services={snapshot.services}
          onOpenApp={() => void openApp()}
        />
      </div>
    </main>
  )
}
