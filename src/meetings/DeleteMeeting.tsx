import { useCallback, useState, type ReactNode } from 'react'
import { commands } from '../shared/bindings'
import { attempt } from './actions'
import { AskDelete, type Target } from './askDelete'
import { ConfirmModal } from '../shared/ui/ConfirmModal'
import { useRecordingId } from './queries'

/** The one confirmation every Delete and Discard in the window opens. */
export function DeleteMeeting({ onRemoved, children }: { onRemoved: (id: number) => void; children: ReactNode }) {
  const [target, setTarget] = useState<Target | null>(null)
  const [open, setOpen] = useState(false)
  const live = useRecordingId() === target?.id
  // Stable, so the menus that ask don't redraw with this.
  const ask = useCallback((next: Target) => {
    setTarget(next)
    setOpen(true)
  }, [])

  const remove = async () => {
    if (!target) return
    setOpen(false)
    const { id } = target
    await attempt(
      async () => {
        await (live ? commands.discardMeeting() : commands.deleteMeeting(id))
        onRemoved(id)
      },
      live ? 'Could not discard the meeting' : 'Could not delete the meeting',
    )
  }

  return (
    <AskDelete.Provider value={ask}>
      {children}
      <ConfirmModal
        open={open}
        title={live ? 'Discard this meeting?' : 'Delete this meeting?'}
        confirmLabel={live ? 'Discard' : 'Delete'}
        onClose={() => setOpen(false)}
        onConfirm={() => void remove()}
      >
        {live
          ? "The recording is deleted and can't be brought back."
          : `The transcript, summary and audio of “${target?.title}” are deleted for good.`}
      </ConfirmModal>
    </AskDelete.Provider>
  )
}
