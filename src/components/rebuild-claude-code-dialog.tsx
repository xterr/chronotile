import { Button } from "@/components/ui/button"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog"

/**
 * Claude Code prunes its own transcripts, so rebuilding that index is lossy in
 * a way an opencode rebuild never is — it has to be confirmed first.
 */
export function RebuildClaudeCodeDialog({
  open,
  onOpenChange,
  onConfirm,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  onConfirm: () => void
}) {
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Rebuild Claude Code index?</DialogTitle>
          <DialogDescription>
            Claude Code deletes transcripts after{" "}
            <code className="font-mono">cleanupPeriodDays</code> (30 days by
            default). Chronotile keeps the usage of deleted transcripts, but a
            rebuild can only re-read the files that still exist — older history
            is lost permanently.
          </DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <Button variant="ghost" size="sm" onClick={() => onOpenChange(false)}>
            Cancel
          </Button>
          <Button variant="destructive" size="sm" onClick={onConfirm}>
            Rebuild
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
