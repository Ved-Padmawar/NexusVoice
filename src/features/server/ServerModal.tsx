import { useState } from 'react'
import { HardDrivesIcon } from '@phosphor-icons/react'
import { useSlice } from '../../app/mirror'
import { Modal, ModalClose } from '../../shared/ui/Modal'
import { Segmented } from '../../shared/ui/Segmented'
import { cn } from '../../shared/utils'
import { SharePanel } from './SharePanel'
import { UsePanel } from './UsePanel'

const TABS = [{ value: 'use', label: 'Use a server' }, { value: 'share', label: 'Share this PC' }] as const

/** Both ends of transcribing on another computer: which one to use, and
 *  letting others use this one. */
export function ServerModal({ open, onClose }: { open: boolean; onClose: () => void }) {
  return (
    <Modal open={open} onClose={onClose} aria-labelledby="server-title" className="w-115">
      {/* Mounted per opening, so it starts from what is saved. */}
      {open && <ServerSettings onClose={onClose} />}
    </Modal>
  )
}

function ServerSettings({ onClose }: { onClose: () => void }) {
  const sharing = useSlice('host', host => host.kind !== 'off')
  const [tab, setTab] = useState<'use' | 'share'>(sharing ? 'share' : 'use')

  return (
    <>
      <div className="flex items-center gap-3 px-6 pt-5 pb-4">
        <span className="grid size-8 shrink-0 place-items-center rounded-[10px] bg-accent-soft text-accent-ink">
          <HardDrivesIcon size={17} weight="duotone" />
        </span>
        <h2 id="server-title" className="flex-1 text-xl font-bold tracking-tight text-fg">Server settings</h2>
        <ModalClose onClick={onClose} />
      </div>
      <div className="px-6 pb-4">
        <Segmented fill value={tab} options={TABS} onChange={setTab} aria-label="Server settings" />
      </div>
      {/* Both panels share one cell, so switching never resizes the dialog. */}
      <div className="grid min-h-89 grid-cols-1 *:col-start-1 *:row-start-1 *:min-w-0">
        <div inert={tab !== 'use'} className={cn('flex flex-col', tab !== 'use' && 'invisible')}><UsePanel onClose={onClose} /></div>
        <div inert={tab !== 'share'} className={cn('flex flex-col', tab !== 'share' && 'invisible')}><SharePanel onClose={onClose} /></div>
      </div>
    </>
  )
}
