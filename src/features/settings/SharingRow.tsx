import { useState, type ReactNode } from 'react'
import { BroadcastIcon, EyeIcon, EyeSlashIcon } from '@phosphor-icons/react'
import { toast } from 'sonner'
import { useSlice } from '../../app/mirror'
import { commands, type HostStatus } from '../../shared/bindings'
import { extractErrorMessage } from '../../shared/errors'
import { CopyButton } from '../../shared/ui/CopyButton'
import { Switch } from '../../shared/ui/Switch'
import { useOnServer } from '../models/queries'
import { useSetting } from './queries'
import { SettingRow } from './SettingRow'

const saveSharing = (enabled: boolean) => commands.setSharing(enabled)
const saveFailed = (e: unknown) => toast.error(extractErrorMessage(e, 'Could not change whether this PC is a server'))

function describe(host: HostStatus, onServer: boolean) {
  if (onServer) return 'Not available while this PC transcribes on a server.'
  switch (host.kind) {
    case 'off': return 'Let your other devices transcribe here.'
    case 'on': return 'Your other devices can connect while NexusVoice is open.'
    case 'failed': return host.message
  }
}

/** Lets the user's other devices transcribe on this PC. */
export function SharingRow() {
  const onServer = useOnServer()
  const host = useSlice('host', status => status)
  const [sharing, choose] = useSetting('sharing', saveSharing, saveFailed)

  return (
    <SettingRow
      icon={<BroadcastIcon size={16} weight="duotone" />}
      title="Use this PC as a server"
      description={
        <p className={`text-xs text-pretty ${!onServer && host.kind === 'failed' ? 'text-danger' : 'text-muted'}`}>
          {describe(host, onServer)}
        </p>
      }
      below={host.kind === 'on' && <Access address={host.address} apiKey={host.apiKey} />}
    >
      <Switch checked={sharing && !onServer} onChange={choose} disabled={onServer} aria-label="Use this PC as a server" />
    </SettingRow>
  )
}

/** What the user enters on the other device. */
function Access({ address, apiKey }: { address: string; apiKey: string }) {
  const [keyShown, setKeyShown] = useState(false)
  const Eye = keyShown ? EyeSlashIcon : EyeIcon

  return (
    <dl className="grid grid-cols-2 divide-x divide-line-soft rounded-lg bg-[light-dark(var(--surface),var(--field))] ring-1 ring-line-soft ring-inset">
      <Detail label="Address" value={address}>
        <CopyButton text={address} label="Copy address" />
      </Detail>
      <Detail label="API key" value={keyShown ? apiKey : '•'.repeat(16)}>
        <button
          type="button"
          aria-label={keyShown ? 'Hide API key' : 'Show API key'}
          onClick={() => setKeyShown(shown => !shown)}
          className="grid size-7 shrink-0 cursor-pointer place-items-center rounded-lg text-muted hover:bg-surface-hover hover:text-fg"
        >
          <Eye size={15} />
        </button>
        <CopyButton text={apiKey} label="Copy API key" />
      </Detail>
    </dl>
  )
}

function Detail({ label, value, children }: { label: string; value: string; children: ReactNode }) {
  return (
    <div className="flex h-11 min-w-0 items-center gap-2 pr-2 pl-3 text-xs">
      <dt className="shrink-0 text-muted">{label}</dt>
      <dd className="flex min-w-0 flex-1 items-center">
        <span className="min-w-0 flex-1 truncate font-mono text-fg">{value}</span>
        {children}
      </dd>
    </div>
  )
}
