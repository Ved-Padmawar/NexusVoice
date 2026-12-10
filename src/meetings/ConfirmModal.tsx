import { useId, type ReactNode } from 'react'
import { Button } from '../shared/ui/Button'
import { Modal, ModalClose } from '../shared/ui/Modal'

/** Asks before something that can't be undone. */
export function ConfirmModal({ open, title, confirmLabel, onConfirm, onClose, children }: {
  open: boolean
  title: string
  confirmLabel: string
  onConfirm: () => void
  onClose: () => void
  children: ReactNode
}) {
  const titleId = useId()
  return (
    <Modal open={open} onClose={onClose} aria-labelledby={titleId} className="w-95">
      <div className="flex items-center justify-between px-5 pt-4.5">
        <h2 id={titleId} className="text-md font-semibold tracking-tight text-fg">{title}</h2>
        <ModalClose onClick={onClose} />
      </div>
      <div className="flex flex-col gap-4 px-5 pt-3 pb-5">
        <p className="text-sm text-pretty text-muted">{children}</p>
        <div className="flex justify-end gap-2">
          <Button variant="ghost" onClick={onClose}>Cancel</Button>
          <Button variant="danger" onClick={onConfirm}>{confirmLabel}</Button>
        </div>
      </div>
    </Modal>
  )
}
