import { useState, type ReactNode } from 'react'
import { ArrowsClockwiseIcon, BroadcastIcon, EyeIcon, EyeSlashIcon, KeyIcon, LinkIcon, ShieldCheckIcon } from '@phosphor-icons/react'
import { toast } from 'sonner'
import { useSlice } from '../../shared/mirror'
import { useChoice } from '../../shared/useChoice'
import { commands } from '../../shared/bindings'
import { extractErrorMessage } from '../../shared/errors'
import { Button } from '../../shared/ui/Button'
import { CopyButton } from '../../shared/ui/CopyButton'
import { Switch } from '../../shared/ui/Switch'
import { cn } from '../../shared/utils'
import { useTranscribeOn } from './queries'

const saveSharing = (enabled: boolean) => commands.setSharing(enabled)
const saveKeyRequired = (required: boolean) => commands.setKeyRequired(required)
const saveFailed = (e: unknown) => toast.error(extractErrorMessage(e, 'Could not change how this PC is shared'))

/** Lets the user's other devices transcribe on this PC. */
export function SharePanel({ onClose }: { onClose: () => void }) {
  const saved = useSlice('settings', settings => settings.host)
  const host = useSlice('host', status => status)
  const { server } = useTranscribeOn()
  const sharing = useChoice('settings', 'host.enabled', saveSharing, saveFailed)
  const keyRequired = useChoice('settings', 'host.requireKey', saveKeyRequired, saveFailed)

  const enabled = sharing.pending ? sharing.pending.value : saved.enabled && !server
  const requireKey = keyRequired.pending ? keyRequired.pending.value : saved.requireKey
  const access = enabled && host.kind === 'on' ? host : null

  let note = 'Off'
  if (enabled) note = host.kind === 'failed' ? host.message : 'On while NexusVoice is open'
  else if (server) note = `Turning this on stops using ${server.name}`

  return (
    <>
      <div className="flex flex-1 flex-col gap-4 px-6 pb-5">
        <p className="text-sm text-pretty text-fg-2">Let your other devices on this network transcribe here, with this PC’s model and graphics card.</p>
        <div className="divide-y divide-line-soft">
          <Line
            icon={<BroadcastIcon size={18} weight="bold" />}
            title="Share this PC"
            note={note}
            noteClass={enabled && host.kind === 'failed' ? 'text-danger' : undefined}
          >
            <Switch checked={enabled} onChange={sharing.choose} aria-label="Share this PC" />
          </Line>
          <Line icon={<LinkIcon size={18} weight="bold" />} title="Address" off={!access} note={access?.address ?? 'Shown while sharing is on'}>
            <CopyButton text={access?.address ?? ''} label="Copy address" />
          </Line>
          <Line
            icon={<ShieldCheckIcon size={18} weight="bold" />}
            title="Require an API key"
            off={!enabled}
            note={requireKey ? 'Only devices with the key can connect' : 'Off: anyone who has the address can connect'}
            noteClass={requireKey ? undefined : 'text-warning'}
          >
            <Switch checked={requireKey} onChange={keyRequired.choose} aria-label="Require an API key" />
          </Line>
          <KeyLine apiKey={access?.apiKey ?? null} />
        </div>
      </div>
      <div className="flex justify-end border-t border-line-soft px-6 py-2">
        <Button variant="tinted" onClick={onClose}>Done</Button>
      </div>
    </>
  )
}

function KeyLine({ apiKey }: { apiKey: string | null }) {
  const [shown, setShown] = useState(false)
  const [renewing, setRenewing] = useState(false)
  const Eye = shown ? EyeSlashIcon : EyeIcon

  const renew = () => {
    setRenewing(false)
    commands.renewHostKey().catch(e => toast.error(extractErrorMessage(e, 'Could not make a new key')))
  }

  let note = '•'.repeat(64)
  if (renewing) note = 'Your devices stop working until you enter the new key'
  else if (shown && apiKey) note = apiKey

  return (
    <Line icon={<KeyIcon size={18} weight="bold" />} title="API key" off={!apiKey} note={note} noteClass="text-clip">
      {renewing ? (
        <Button variant="danger" size="sm" autoFocus className="bg-danger-soft" onBlur={() => setRenewing(false)} onClick={renew}>New key</Button>
      ) : (
        <span className="flex">
          <Button variant="ghost" size="icon-sm" aria-label="Make a new key" className="text-muted" onClick={() => setRenewing(true)}><ArrowsClockwiseIcon size={15} weight="bold" /></Button>
          <Button variant="ghost" size="icon-sm" aria-label={shown ? 'Hide API key' : 'Show API key'} className="text-muted" onClick={() => setShown(s => !s)}><Eye size={15} /></Button>
          <CopyButton text={apiKey ?? ''} label="Copy API key" />
        </span>
      )}
    </Line>
  )
}

type LineProps = { icon: ReactNode; title: string; note: string; noteClass?: string; off?: boolean; children: ReactNode }

/** One line: what it is, then its control. Dimmed while it does nothing. */
function Line({ icon, title, note, noteClass, off, children }: LineProps) {
  return (
    <div inert={off} className={cn('flex h-14 items-center gap-3 transition-opacity', off && 'opacity-45')}>
      <span className="grid w-4.5 shrink-0 place-items-center text-muted">{icon}</span>
      <div className="min-w-0 flex-1">
        <p className="text-sm font-semibold text-fg">{title}</p>
        <p className={cn('truncate text-xs text-muted', noteClass)}>{note}</p>
      </div>
      {children}
    </div>
  )
}
