import { useState } from 'react'
import { HardDrivesIcon, SlidersHorizontalIcon } from '@phosphor-icons/react'
import { toast } from 'sonner'
import { useSlice } from '../../app/mirror'
import { useChoice } from '../../app/useChoice'
import { commands, type Link } from '../../shared/bindings'
import { extractErrorMessage } from '../../shared/errors'
import { Button } from '../../shared/ui/Button'
import { Segmented } from '../../shared/ui/Segmented'
import { ServerModal } from '../models/ServerModal'
import { SettingRow, SettingsCard } from './SettingRow'
import { SharingRow } from './SharingRow'

const PLACES = [{ value: 'here', label: 'This PC' }, { value: 'server', label: 'Server' }] as const

const saveEnabled = (enabled: boolean) => commands.setServerEnabled(enabled)
const saveFailed = (e: unknown) => toast.error(extractErrorMessage(e, 'Could not switch where NexusVoice transcribes'))

function statusOf(link: Link, address: string) {
  switch (link.kind) {
    case 'online': return `Connected to ${address}`
    case 'offline': return link.message
    // Off until Rust has made the switch.
    case 'off':
    case 'connecting': return `Connecting to ${address}…`
  }
}

/** Where recordings are transcribed, this PC or the user's own server, and
 *  whether this PC is such a server for others. */
export function ServerSection() {
  const server = useSlice('settings', settings => settings.server)
  const link = useSlice('server', status => status.link)
  const [modalOpen, setModalOpen] = useState(false)
  const { pending, choose } = useChoice('settings', 'server.enabled', saveEnabled, saveFailed)
  const enabled = pending ? pending.value : server.enabled
  const offline = enabled && link.kind === 'offline'

  const pick = (place: 'here' | 'server') => {
    if (place === 'server' && server.address === '') setModalOpen(true)
    else choose(place === 'server')
  }

  return (
    <SettingsCard className="mb-4 shrink-0">
      <SettingRow
        icon={<HardDrivesIcon size={16} weight="duotone" />}
        title="Transcribe on"
        description={
          <p className={`truncate text-xs ${offline ? 'text-danger' : 'text-muted'}`}>
            {enabled ? statusOf(link, server.address) : 'Your audio never leaves this PC.'}
          </p>
        }
      >
        {server.address !== '' && (
          <Button variant="chip" size="sm" onClick={() => setModalOpen(true)}>
            <SlidersHorizontalIcon size={12} weight="bold" />
            Configure
          </Button>
        )}
        <Segmented value={enabled ? 'server' : 'here'} options={PLACES} onChange={pick} aria-label="Transcribe on" />
      </SettingRow>
      <SharingRow />
      <ServerModal open={modalOpen} onClose={() => setModalOpen(false)} />
    </SettingsCard>
  )
}
