import { useState, type SubmitEvent } from 'react'
import { KeyIcon, LinkIcon, PlugsConnectedIcon, SpinnerGapIcon } from '@phosphor-icons/react'
import { mirrored, useSlice } from '../../app/mirror'
import { commands } from '../../shared/bindings'
import { extractErrorMessage } from '../../shared/errors'
import { Button } from '../../shared/ui/Button'
import { Field } from '../../shared/ui/Field'
import { Modal, ModalClose } from '../../shared/ui/Modal'
import { TextInput } from '../../shared/ui/TextInput'

/** Where the user's own server is. Connecting checks it first, then switches to it. */
export function ServerModal({ open, onClose }: { open: boolean; onClose: () => void }) {
  return (
    <Modal open={open} onClose={onClose} aria-labelledby="server-title" className="w-115">
      {/* Mounted per opening, so the form starts from what is saved. */}
      {open && <ServerForm onClose={onClose} />}
    </Modal>
  )
}

function ServerForm({ onClose }: { onClose: () => void }) {
  const saved = useSlice('settings', settings => settings.server.address)
  const [address, setAddress] = useState(saved)
  // The saved key never comes back from Rust: typing replaces it.
  const [apiKey, setApiKey] = useState('')
  const [connecting, setConnecting] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const keySaved = saved !== '' && address.trim() === saved
  const ready = address.trim() !== '' && (keySaved || apiKey.trim() !== '')

  const connect = async (e: SubmitEvent) => {
    e.preventDefault()
    setConnecting(true)
    setError(null)
    try {
      const { rev } = await commands.connectServer(address, apiKey.trim() || null)
      await mirrored(rev)
      onClose()
    } catch (e) {
      setError(extractErrorMessage(e, 'Could not connect to the server'))
      setConnecting(false)
    }
  }

  return (
    <form onSubmit={connect}>
      <div className="flex items-center gap-3 px-6 pt-5 pb-4">
        <div className="flex-1">
          <h2 id="server-title" className="text-xl font-bold tracking-tight text-fg">Your server</h2>
          <p className="text-xs text-muted">Transcribe on another computer with NexusVoice. Turn on “Use this PC as a server” there, in Settings → Voice.</p>
        </div>
        <ModalClose onClick={onClose} />
      </div>

      <div className="flex flex-col gap-4 px-6 pb-5">
        <Field label="Address">
          <TextInput
            icon={<LinkIcon size={14} />}
            name="server-address"
            autoComplete="off"
            spellCheck={false}
            value={address}
            onChange={e => setAddress(e.target.value)}
            placeholder="http://192.168.1.20:7870"
            className="font-mono"
          />
        </Field>
        <Field label="API key">
          <TextInput
            icon={<KeyIcon size={14} />}
            name="server-api-key"
            type="password"
            autoComplete="off"
            spellCheck={false}
            value={apiKey}
            onChange={e => setApiKey(e.target.value)}
            placeholder={keySaved ? 'Saved in your system keychain - type to replace' : 'Shown on that computer'}
            className="font-mono placeholder:font-sans"
          />
        </Field>
        {/* Two lines tall either way, so an error moves nothing. */}
        <p role={error ? 'alert' : undefined} className={`h-8 text-xs text-pretty ${error ? 'text-danger' : 'text-muted'}`}>
          {error ?? 'Your recordings are sent to this server. Over the internet, use an https address so nobody can listen in.'}
        </p>
      </div>

      <div className="flex justify-end gap-2 border-t border-line-soft px-6 py-3.5">
        <Button variant="ghost" onClick={onClose}>Cancel</Button>
        <Button type="submit" variant="primary" disabled={!ready || connecting}>
          {connecting
            ? <SpinnerGapIcon size={13} weight="bold" className="animate-spin" />
            : <PlugsConnectedIcon size={13} weight="bold" />}
          {connecting ? 'Connecting…' : 'Connect'}
        </Button>
      </div>
    </form>
  )
}
