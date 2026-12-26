import { DesktopIcon, GearIcon, HardDrivesIcon, PlugsIcon, SpinnerGapIcon, WarningCircleIcon } from '@phosphor-icons/react'
import { useSlice } from '../../shared/mirror'
import { useDelayedFlag } from '../../shared/hooks'
import { Button } from '../../shared/ui/Button'
import { Select } from '../../shared/ui/Select'
import { cn } from '../../shared/utils'
import { useTranscribeOn } from './queries'
import { SERVER_ICONS } from './serverIcons'

const HERE = 'here'
const SETTINGS = 'settings'

/** Which computer transcribes, and so whose models the page shows. */
export function TranscribeOn({ onSettings }: { onSettings: () => void }) {
  const { server, link, choose } = useTranscribeOn()
  const saved = useSlice('settings', settings => settings.server.saved)
  const shared = useSlice('host', host => host.kind === 'on')
  const offline = server !== null && link.kind === 'offline'

  let status = null
  if (offline) status = { text: 'Offline', dot: 'bg-danger' }
  else if (server) status = link.kind === 'online' ? { text: 'Connected', dot: 'bg-success' } : { text: 'Connecting…', dot: 'bg-muted' }
  else if (shared) status = { text: 'Shared with your devices', dot: 'bg-success' }

  return (
    <div className="flex items-center gap-2.5">
      <h2 className="text-lg font-semibold tracking-tight text-fg">Models on</h2>
      <span className="block w-44">
        <Select
          aria-label="Transcribe on"
          icon={offline ? <WarningCircleIcon size={14} weight="bold" className="text-danger" /> : undefined}
          value={server ? String(server.id) : HERE}
          options={[
            { value: HERE, label: 'This PC', icon: <DesktopIcon size={14} weight="bold" />, dividerAfter: saved.length === 0 },
            ...saved.map((s, i) => {
              const { Icon } = SERVER_ICONS[s.icon]
              return {
                value: String(s.id),
                label: s.name,
                icon: <Icon size={14} weight="bold" />,
                dividerAfter: i === saved.length - 1,
              }
            }),
            { value: SETTINGS, label: 'Server settings', icon: <GearIcon size={14} weight="bold" /> },
          ]}
          onChange={value => {
            if (value === SETTINGS) onSettings()
            else choose(value === HERE ? null : Number(value))
          }}
          className={cn(
            'h-8 rounded-lg text-xs font-semibold',
            server && !offline && 'bg-accent-soft text-accent-ink ring-accent-line',
            offline && 'ring-danger/40',
          )}
        />
      </span>
      {status && (
        <span role="status" className={cn('flex items-center gap-1.5 text-xs font-medium', offline ? 'text-danger' : 'text-muted')}>
          <span className={cn('size-1.5 rounded-full', status.dot)} />
          {status.text}
        </span>
      )}
    </div>
  )
}

/** In place of a server's models while it can't be reached. */
export function ServerUnreachable({ onSettings }: { onSettings: () => void }) {
  const { server, link, choose } = useTranscribeOn()
  const offline = link.kind === 'offline'
  // Most connections open too fast for a spinner.
  const shown = useDelayedFlag(!offline)
  if (!server || (!offline && !shown)) return null

  return (
    <div className="flex flex-1 flex-col items-center justify-center gap-3 pb-16 text-center">
      <span className={cn('grid size-11 place-items-center rounded-full', offline ? 'bg-danger-soft text-danger' : 'bg-accent-soft text-accent-ink')}>
        {offline ? <PlugsIcon size={20} weight="bold" /> : <SpinnerGapIcon size={20} weight="bold" className="animate-spin" />}
      </span>
      <div>
        <p className="text-base font-semibold text-fg">{offline ? `Can’t connect to ${server.name}` : `Connecting to ${server.name}`}</p>
        <p className="mt-1 h-15 max-w-88 text-sm text-pretty text-muted">
          {offline ? `${link.message} This keeps trying by itself.` : 'Its models show up here in a moment.'}
        </p>
      </div>
      <div className="flex gap-2">
        <Button variant="tinted" onClick={() => choose(null)}><DesktopIcon size={13} weight="bold" />Use This PC</Button>
        <Button variant="secondary" onClick={onSettings}><HardDrivesIcon size={13} weight="bold" />Server settings</Button>
      </div>
    </div>
  )
}
