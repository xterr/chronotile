import { useState, type FormEvent } from "react"

import { Button } from "@/components/ui/button"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog"
import { Input } from "@/components/ui/input"
import { useDashboard } from "@/state/dashboard-context"

interface AddRemoteServiceDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
}

export function AddRemoteServiceDialog({
  open,
  onOpenChange,
}: AddRemoteServiceDialogProps) {
  const { addService } = useDashboard()
  const [url, setUrl] = useState("")
  const [password, setPassword] = useState("")
  const [error, setError] = useState<string | null>(null)
  const [saving, setSaving] = useState(false)

  const close = (next: boolean) => {
    if (!next) {
      setUrl("")
      setPassword("")
      setError(null)
    }
    onOpenChange(next)
  }

  const submit = async (event: FormEvent) => {
    event.preventDefault()
    setError(null)
    setSaving(true)
    try {
      await addService({ url: url.trim(), password })
      close(false)
    } catch (err) {
      setError(String(err))
    } finally {
      setSaving(false)
    }
  }

  return (
    <Dialog open={open} onOpenChange={close}>
      <DialogContent>
        <form
          className="flex flex-col gap-4"
          onSubmit={(event) => void submit(event)}
        >
          <DialogHeader>
            <DialogTitle>Add remote service</DialogTitle>
            <DialogDescription>
              An OpenCode 2.x service reachable over HTTP. The password is
              stored in Chronotile's config with owner-only permissions.
            </DialogDescription>
          </DialogHeader>
          <label className="flex flex-col gap-1.5">
            <span className="text-xs font-medium">URL</span>
            <Input
              required
              type="url"
              autoFocus
              placeholder="http://127.0.0.1:4096"
              value={url}
              onChange={(event) => setUrl(event.target.value)}
            />
          </label>
          <label className="flex flex-col gap-1.5">
            <span className="text-xs font-medium">Password</span>
            <Input
              type="password"
              autoComplete="off"
              value={password}
              onChange={(event) => setPassword(event.target.value)}
            />
          </label>
          {error && (
            <p className="cursor-auto text-xs text-destructive select-text">
              {error}
            </p>
          )}
          <DialogFooter>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              onClick={() => close(false)}
            >
              Cancel
            </Button>
            <Button
              type="submit"
              size="sm"
              disabled={saving || url.trim() === ""}
            >
              {saving ? "Adding…" : "Add service"}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
