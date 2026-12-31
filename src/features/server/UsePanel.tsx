import { useState, type ReactNode, type SubmitEvent } from 'react'
import {
  CheckCircleIcon, CheckIcon, KeyIcon, LinkIcon, PencilSimpleIcon, PlugsConnectedIcon, PlugsIcon,
  PlusIcon, SpinnerGapIcon, TagIcon, TrashIcon, WarningCircleIcon,
} from '@phosphor-icons/react'
import { mirrored, useSlice } from '../../shared/mirror'
import { commands, type Committed, type SavedServer_Serialize as SavedServer, type ServerIcon } from '../../shared/bindings'
import { extractErrorMessage } from '../../shared/errors'
import { Button } from '../../shared/ui/Button'
import { IconButton } from '../../shared/ui/IconButton'
import { Field } from '../../shared/ui/Field'
import { Select } from '../../shared/ui/Select'
import { TextInput } from '../../shared/ui/TextInput'
import { cn } from '../../shared/utils'
import { useTranscribeOn } from './queries'
import { SERVER_ICONS } from './serverIcons'

const ICON_OPTIONS = (Object.keys(SERVER_ICONS) as ServerIcon[]).map(value => {
  const { label, Icon } = SERVER_ICONS[value]
  return { value, label, icon: <Icon size={14} weight="fill" /> }
})

/** The saved servers, or the form that adds or changes one. */
export function UsePanel({ onClose }: { onClose: () => void }) {
  const saved = useSlice('settings', settings => settings.server.saved)
  const [form, setForm] = useState<SavedServer | 'new' | null>(null)
  // Removing the last one goes back to adding the first.
  const first = saved.length === 0

  if (first || form === 'new') {
    return <ServerForm key="new" saved={null} backLabel={first ? 'Cancel' : 'Back'} onBack={first ? onClose : () => setForm(null)} onSaved={onClose} />
  }
  if (form) return <ServerForm saved={form} backLabel="Back" onBack={() => setForm(null)} onSaved={() => setForm(null)} />
  return (
    <>
      <div className="flex flex-1 flex-col gap-4 px-6 pb-5">
        <p className="text-sm text-pretty text-fg-2">Let another computer do the transcribing. Only one is used at a time.</p>
        <ul className="-mx-6 h-56 divide-y divide-line-soft overflow-y-auto overscroll-none px-6">
          {saved.map(server => <ServerRow key={server.id} server={server} onEdit={() => setForm(server)} />)}
          <li>
            <button
              type="button"
              onClick={() => setForm('new')}
              className="flex h-14 w-full cursor-pointer items-center gap-3 text-sm font-semibold text-muted transition-colors hover:text-fg"
            >
              <span className="grid w-4.5 place-items-center"><PlusIcon size={15} weight="bold" /></span>
              Add a server
            </button>
          </li>
        </ul>
      </div>
      <div className="flex justify-end border-t border-line-soft px-6 py-2">
        <Button variant="tinted" onClick={onClose}>Done</Button>
      </div>
    </>
  )
}

function ServerRow({ server, onEdit }: { server: SavedServer; onEdit: () => void }) {
  const { server: used, link, choose } = useTranscribeOn()
  const using = used?.id === server.id
  const offline = using && link.kind === 'offline'

  const { Icon } = SERVER_ICONS[server.icon]
  let icon: ReactNode = <Icon size={18} weight="bold" className="text-muted" />
  let note = server.address
  if (offline) {
    icon = <WarningCircleIcon size={18} weight="fill" className="text-danger" />
    note = 'Offline'
  } else if (using && link.kind === 'online') {
    icon = <CheckCircleIcon size={18} weight="fill" className="text-success" />
    note = 'Connected'
  } else if (using) {
    icon = <SpinnerGapIcon size={18} weight="bold" className="animate-spin text-muted" />
    note = 'Connecting…'
  }

  return (
    <li className="flex h-14 items-center gap-3">
      {icon}
      <div className="min-w-0 flex-1">
        <p className="truncate text-sm font-semibold text-fg">{server.name}</p>
        <p className={cn('truncate text-xs', offline ? 'text-danger' : 'text-muted')}>{note}</p>
      </div>
      <IconButton aria-label={`Edit ${server.name}`} onClick={onEdit}>
        <PencilSimpleIcon size={15} weight="bold" />
      </IconButton>
      <Button variant={using ? 'secondary' : 'tinted'} size="sm" className="w-26" onClick={() => choose(using ? null : server.id)}>
        {using ? <PlugsIcon size={13} weight="bold" /> : <PlugsConnectedIcon size={13} weight="bold" />}
        {using ? 'Disconnect' : 'Connect'}
      </Button>
    </li>
  )
}

type FormProps = { saved: SavedServer | null; backLabel: string; onBack: () => void; onSaved: () => void }

function ServerForm({ saved, backLabel, onBack, onSaved }: FormProps) {
  const [address, setAddress] = useState(saved?.address ?? '')
  // The saved key never comes back from Rust: typing replaces it.
  const [apiKey, setApiKey] = useState('')
  const [name, setName] = useState(saved?.name ?? '')
  const [icon, setIcon] = useState<ServerIcon>(saved?.icon ?? 'server')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [removing, setRemoving] = useState(false)
  const keySaved = saved?.hasKey && address.trim() === saved.address

  const run = async (change: () => Promise<Committed>, failed: string, done: () => void) => {
    setBusy(true)
    setError(null)
    try {
      await mirrored((await change()).rev)
      done()
    } catch (e) {
      setError(extractErrorMessage(e, failed))
      setBusy(false)
    }
  }

  const submit = (e: SubmitEvent) => {
    e.preventDefault()
    void run(() => commands.saveServer({ id: saved?.id ?? null, name, icon, address, apiKey }), 'Could not connect to the server', onSaved)
  }
  const remove = (id: number) => void run(() => commands.removeServer(id), 'Could not remove the server', onBack)

  let action = { icon: <PlugsConnectedIcon size={13} weight="bold" />, label: 'Connect' }
  if (saved) action = { icon: <CheckIcon size={13} weight="bold" />, label: 'Save' }
  if (busy) action = { icon: <SpinnerGapIcon size={13} weight="bold" className="animate-spin" />, label: saved ? 'Saving…' : 'Connecting…' }

  return (
    <form className="flex flex-1 flex-col" onSubmit={submit}>
      <div className="flex flex-1 flex-col gap-4 px-6 pb-5">
        <p className="text-sm text-pretty text-fg-2">Enter what “Share this PC” shows on the other computer.</p>
        <Field label="Address">
          <TextInput
            icon={<LinkIcon size={14} weight="bold" />}
            name="server-address"
            autoComplete="off"
            spellCheck={false}
            value={address}
            onChange={e => setAddress(e.target.value)}
            placeholder="http://192.168.1.20:7870"
          />
        </Field>
        <Field label="API key">
          <TextInput
            icon={<KeyIcon size={14} weight="bold" />}
            name="server-api-key"
            type="password"
            autoComplete="off"
            value={apiKey}
            onChange={e => setApiKey(e.target.value)}
            placeholder={keySaved ? 'Saved - type to replace' : 'Leave empty if it doesn’t ask for one'}
          />
        </Field>
        <div className="grid grid-cols-[1fr_8rem] gap-2">
          <Field label="Name">
            <TextInput
              icon={<TagIcon size={14} weight="bold" />}
              name="server-name"
              autoComplete="off"
              maxLength={40}
              value={name}
              onChange={e => setName(e.target.value)}
              placeholder="Empty uses its own name"
            />
          </Field>
          <Field as="div" label="Icon">
            <Select aria-label="Icon" value={icon} options={ICON_OPTIONS} onChange={setIcon} />
          </Field>
        </div>
        {/* Two lines tall either way, so an error moves nothing. */}
        <p role={error ? 'alert' : undefined} className={cn('h-8 text-xs text-pretty', error ? 'text-danger' : 'text-muted')}>
          {error ?? 'Your recordings are sent to that computer. Over the internet, use an https address so nobody can listen in.'}
        </p>
      </div>
      <div className="flex gap-2 border-t border-line-soft px-6 py-2">
        {saved && (removing ? (
          <Button variant="danger-confirm" autoFocus className="w-32" disabled={busy} onBlur={() => setRemoving(false)} onClick={() => remove(saved.id)}>
            Yes, remove it
          </Button>
        ) : (
          <Button variant="danger" className="w-32" disabled={busy} onClick={() => setRemoving(true)}>
            <TrashIcon size={13} weight="bold" />
            Remove server
          </Button>
        ))}
        <Button variant="ghost" className="ml-auto" onClick={onBack}>{backLabel}</Button>
        <Button type="submit" variant="tinted" disabled={!address.trim() || busy}>
          {action.icon}
          {action.label}
        </Button>
      </div>
    </form>
  )
}
