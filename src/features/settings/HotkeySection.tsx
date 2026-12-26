import { useState, useCallback, useRef, useEffect } from 'react'
import { toast } from 'sonner'
import { CheckIcon, CircleNotchIcon, KeyboardIcon, MicrophoneIcon, FloppyDiskIcon, XIcon, PencilSimpleIcon, RecordIcon, type Icon } from '@phosphor-icons/react'
import { commands } from '../../shared/bindings'
import { extractErrorMessage } from '../../shared/errors'
import type { HotkeyKind } from '../../shared/types'
import { HotkeyKeys } from '../../shared/ui/Kbd'
import { mirrored, useSlice } from '../../shared/mirror'

type HotkeyConfig = {
  kind: HotkeyKind
  title: string
  description: string
  icon: Icon
}

const MODIFIERS: Record<string, string> = { Control: 'Ctrl', Alt: 'Alt', Shift: 'Shift', Meta: 'Super' }

/** Names the physical key (`code`), not the character it types, so Shift+1 is
 *  "Shift+1" rather than "Shift+!" and the same key works on any layout. */
function getKeyName({ key, code }: KeyboardEvent): string {
  if (MODIFIERS[key]) return MODIFIERS[key]
  if (code.startsWith('Key')) return code.slice(3)
  if (code.startsWith('Digit')) return code.slice(5)
  if (code === 'Enter') return 'Return'
  return code
}

const ORDER = ['Ctrl', 'Alt', 'Shift', 'Super']

/** Every action is a same-size icon, so editing swaps them without a shift. */
const ACTION = 'grid size-8 cursor-pointer place-items-center rounded-lg text-fg-2 disabled:cursor-default disabled:opacity-50 disabled:hover:bg-transparent disabled:hover:text-fg-2'

function buildShortcut(keys: string[]): string {
  const mods: string[] = []
  let main = ''
  for (const k of keys) {
    if (ORDER.includes(k)) mods.push(k)
    else main = k
  }
  mods.sort((a, b) => ORDER.indexOf(a) - ORDER.indexOf(b))
  return main ? [...mods, main].join('+') : mods.join('+')
}

function HotkeyCard({ config, currentHotkey, inactive }: {
  config: HotkeyConfig
  currentHotkey: string | null
  /** Saved, but the OS did not grant it, usually because another app holds it. */
  inactive: boolean
}) {
  const [pressedKeys, setPressedKeys] = useState<string[]>([])
  const [isListening, setIsListening] = useState(false)
  const [saving, setSaving] = useState(false)
  const hotkeyRef = useRef<HTMLDivElement>(null)
  const keysRef = useRef<Set<string>>(new Set())
  const suspendedRef = useRef(false)
  const Icon = config.icon

  const resumeHotkeys = useCallback(() => {
    if (!suspendedRef.current) return
    suspendedRef.current = false
    // A shortcut another app took meanwhile shows as not active.
    commands.resumeHotkeys().catch(() => {})
  }, [])

  // Closing the page mid-edit binds the shortcuts again.
  useEffect(() => resumeHotkeys, [resumeHotkeys])

  // Released while recording, or pressing an existing combination would fire it.
  const startListening = useCallback(() => {
    if (saving) return
    if (!suspendedRef.current) {
      suspendedRef.current = true
      commands.suspendHotkeys().catch(() => {})
    }
    setIsListening(true)
    setPressedKeys([])
    keysRef.current.clear()
  }, [saving])

  const cancelListening = useCallback(() => {
    setIsListening(false)
    setPressedKeys([])
    keysRef.current.clear()
    resumeHotkeys()
  }, [resumeHotkeys])

  useEffect(() => {
    if (!isListening) return
    const onDown = (e: KeyboardEvent) => {
      e.preventDefault()
      e.stopPropagation()
      // Escape backs out of the edit; it is never part of a shortcut.
      if (e.key === 'Escape') { cancelListening(); return }
      const n = getKeyName(e)
      if (!keysRef.current.has(n)) {
        keysRef.current.add(n)
        setPressedKeys(Array.from(keysRef.current))
      }
    }
    // The first release ends the capture; the keys held so far are the shortcut.
    const onUp = (e: KeyboardEvent) => {
      e.preventDefault()
      e.stopPropagation()
      setIsListening(false)
    }
    window.addEventListener('keydown', onDown, true)
    window.addEventListener('keyup', onUp, true)
    return () => {
      window.removeEventListener('keydown', onDown, true)
      window.removeEventListener('keyup', onUp, true)
    }
  }, [isListening, cancelListening])

  const editing = isListening || pressedKeys.length > 0

  // Clicking elsewhere drops an unsaved edit, so only one card is ever editing.
  useEffect(() => {
    if (!editing || saving) return
    const onOutside = (e: MouseEvent) => {
      if (hotkeyRef.current && !hotkeyRef.current.contains(e.target as Node)) cancelListening()
    }
    document.addEventListener('mousedown', onOutside)
    return () => document.removeEventListener('mousedown', onOutside)
  }, [editing, saving, cancelListening])

  const handleSaveHotkey = async () => {
    if (!pressedKeys.length) {
      toast.error('Press a key combination first')
      return
    }
    const shortcut = buildShortcut(pressedKeys)
    if (!shortcut) {
      toast.error('Invalid combination - use modifier + key')
      return
    }
    // Claimed before the await so closing the page mid-save can't restore it.
    const wasSuspended = suspendedRef.current
    suspendedRef.current = false
    setSaving(true)
    try {
      const { rev } = await commands.setHotkey(config.kind, shortcut)
      await mirrored(rev)
      toast.success(`${config.title} hotkey saved`)
    } catch (e: unknown) {
      // A failed save ends the edit, so the saved shortcuts come back now.
      suspendedRef.current = wasSuspended
      resumeHotkeys()
      toast.error(extractErrorMessage(e, `Failed to register the ${config.title.toLowerCase()} hotkey.`))
    } finally {
      setPressedKeys([])
      keysRef.current.clear()
      setSaving(false)
    }
  }

  const handleRemoveHotkey = async () => {
    try {
      const { rev } = await commands.setHotkey(config.kind, null)
      await mirrored(rev)
    } catch (e: unknown) {
      toast.error(extractErrorMessage(e, `Failed to remove the ${config.title.toLowerCase()} hotkey.`))
    }
  }

  const hotkeyName = `${config.title.toLowerCase()} hotkey`

  return (
    <div ref={hotkeyRef} className="flex items-center gap-3 px-4 py-2.5">
      <span className={`grid size-8 shrink-0 place-items-center rounded-[10px] ${currentHotkey ? 'bg-accent-soft text-accent-ink' : 'bg-field text-muted ring-1 ring-line-soft ring-inset'}`}>
        <Icon size={16} weight="bold" />
      </span>

      <span className="min-w-0 flex-1">
        <span className="block text-sm font-semibold text-fg">{config.title}</span>
        {inactive ? (
          <span className="block truncate text-xs text-danger">Not active: another app is using this shortcut</span>
        ) : (
          <span className="block truncate text-xs text-muted">{config.description}</span>
        )}
      </span>

      <button
        type="button"
        onClick={startListening}
        aria-label={`Click to record ${hotkeyName}`}
        className={`flex h-9 min-w-40 cursor-pointer items-center justify-center gap-1 rounded-lg px-3 ring-1 ring-inset transition ${editing ? 'bg-accent-soft ring-accent' : 'bg-field ring-line-soft hover:ring-line'}`}
      >
        {pressedKeys.length > 0 ? (
          <HotkeyKeys keys={pressedKeys} />
        ) : isListening ? (
          <span className="flex items-center gap-1.5 text-xs font-semibold text-accent-ink">
            <RecordIcon size={14} weight="fill" />Press the keys
          </span>
        ) : currentHotkey ? (
          <HotkeyKeys keys={currentHotkey.split('+')} />
        ) : (
          <span className="text-xs text-muted">Click to set</span>
        )}
      </button>

      <span className="flex shrink-0 gap-1">
        {editing ? (
          <>
            <button
              type="button"
              aria-label={`Save ${hotkeyName}`}
              data-tip="Save"
              disabled={saving || pressedKeys.length === 0}
              onClick={handleSaveHotkey}
              className={`${ACTION} bg-accent-soft text-accent-ink hover:bg-accent hover:text-accent-fg`}
            >
              {saving ? <CircleNotchIcon size={14} weight="bold" className="animate-spin" /> : <CheckIcon size={14} weight="bold" />}
            </button>
            <button
              type="button"
              aria-label="Cancel"
              data-tip="Cancel"
              disabled={saving}
              onClick={cancelListening}
              className={`${ACTION} hover:bg-field hover:text-fg`}
            >
              <XIcon size={14} weight="bold" />
            </button>
          </>
        ) : (
          <>
            <button
              type="button"
              aria-label={`Change ${hotkeyName}`}
              disabled={!currentHotkey}
              onClick={startListening}
              className={`${ACTION} hover:bg-accent-soft hover:text-accent-ink`}
            >
              <PencilSimpleIcon size={14} weight="bold" />
            </button>
            <button
              type="button"
              aria-label={`Remove ${hotkeyName}`}
              disabled={!currentHotkey}
              onClick={handleRemoveHotkey}
              className={`${ACTION} hover:bg-danger-soft hover:text-danger`}
            >
              <XIcon size={14} weight="bold" />
            </button>
          </>
        )}
      </span>
    </div>
  )
}

const HOTKEY_CONFIGS: HotkeyConfig[] = [
  {
    kind: 'pushToTalk',
    title: 'Recording',
    description: 'Hold to record, let go to paste.',
    icon: KeyboardIcon,
  },
  {
    kind: 'dictation',
    title: 'Dictation',
    description: 'Start, pause or resume hands-free.',
    icon: MicrophoneIcon,
  },
  {
    kind: 'dictationCommit',
    title: 'Finish dictation',
    description: 'Save without the pill’s button.',
    icon: FloppyDiskIcon,
  },
]

export function HotkeySection() {
  const hotkeys = useSlice('settings', settings => settings.hotkeys)
  const bound = useSlice('hotkeys', granted => granted)

  return (
    <div className="flex flex-col divide-y divide-line-soft rounded-2xl bg-panel ring-1 ring-line-soft ring-inset">
      {HOTKEY_CONFIGS.map(config => {
        const saved = hotkeys[config.kind]
        const inactive = saved !== null && bound[config.kind] !== saved
        return <HotkeyCard key={config.kind} config={config} currentHotkey={saved} inactive={inactive} />
      })}
    </div>
  )
}
