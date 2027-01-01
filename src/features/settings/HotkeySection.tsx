import { useCallback, useEffect, useRef, useState } from 'react'
import {
  ArrowsClockwiseIcon, CheckIcon, CircleNotchIcon, FloppyDiskIcon, KeyboardIcon, MicrophoneIcon, RecordIcon, XIcon, type Icon,
} from '@phosphor-icons/react'
import { commands } from '../../shared/bindings'
import { extractErrorMessage, hasErrorCode } from '../../shared/errors'
import { useFlash } from '../../shared/hooks'
import { mirrored, useSlice } from '../../shared/mirror'
import { toastError } from '../../shared/toastError'
import type { HotkeyKind } from '../../shared/types'
import { IconButton } from '../../shared/ui/IconButton'
import { HotkeyKeys } from '../../shared/ui/Kbd'
import { cn } from '../../shared/utils'

type HotkeyConfig = {
  kind: HotkeyKind
  title: string
  description: string
  icon: Icon
}

const MODIFIERS: Record<string, string> = { Control: 'Ctrl', Alt: 'Alt', Shift: 'Shift', Meta: 'Super' }
const ORDER = Object.values(MODIFIERS)

/** Names the physical key (`code`), not the character it types, so Shift+1 is
 *  "Shift+1" rather than "Shift+!" and the same key works on any layout. */
function getKeyName({ key, code }: KeyboardEvent): string {
  if (MODIFIERS[key]) return MODIFIERS[key]
  if (code.startsWith('Key')) return code.slice(3)
  if (code.startsWith('Digit')) return code.slice(5)
  if (code === 'Enter') return 'Return'
  return code
}

/** The modifiers held after `e`. On Linux its flags are those from before it. */
const heldModifiers = (e: KeyboardEvent) => ORDER.filter((name, i) =>
  name === MODIFIERS[e.key] ? e.type === 'keydown' : [e.ctrlKey, e.altKey, e.shiftKey, e.metaKey][i])

const TAKEN = 'Used by another app. Free it or pick others.'

/** A shortcut another app took meanwhile shows as not active. */
const bindHotkeys = () => { commands.resumeHotkeys().catch(() => {}) }

type Refused = { keys: string[]; why: string; taken: boolean }

function HotkeyCard({ config, currentHotkey, inactive }: {
  config: HotkeyConfig
  currentHotkey: string | null
  /** Saved, but the OS did not grant it, usually because another app holds it. */
  inactive: boolean
}) {
  const [listening, setListening] = useState(false)
  const [pressed, setPressed] = useState<string[]>([])
  const [hint, setHint] = useState('')
  const [refused, setRefused] = useState<Refused | null>(null)
  const [saving, setSaving] = useState(false)
  const [saved, flashSaved] = useFlash(false, 1500)
  const cardRef = useRef<HTMLDivElement>(null)
  const suspendedRef = useRef(false)
  const Icon = config.icon
  const hotkeyName = `${config.title.toLowerCase()} hotkey`

  const resumeHotkeys = useCallback(() => {
    if (!suspendedRef.current) return
    suspendedRef.current = false
    bindHotkeys()
  }, [])

  // Closing the page mid-edit binds the shortcuts again.
  useEffect(() => resumeHotkeys, [resumeHotkeys])

  const stop = useCallback(() => {
    setListening(false)
    setPressed([])
    setHint('')
  }, [])

  const cancel = useCallback(() => {
    stop()
    setRefused(null)
    resumeHotkeys()
  }, [stop, resumeHotkeys])

  const startListening = () => {
    if (saving || listening) return
    // Released while recording, or pressing an existing combination would fire it.
    suspendedRef.current = true
    commands.suspendHotkeys().catch(() => {})
    setRefused(null)
    setPressed([])
    setHint('')
    setListening(true)
  }

  const save = useCallback(async (keys: string[]) => {
    setSaving(true)
    setRefused(null)
    // The save binds them: closing the page meanwhile must not bind the old ones.
    suspendedRef.current = false
    try {
      const { rev } = await commands.setHotkey(config.kind, keys.join('+'))
      await mirrored(rev)
      flashSaved(true)
    } catch (e: unknown) {
      const taken = hasErrorCode(e, 'hotkey_already_in_use')
      setRefused({ keys, taken, why: taken ? TAKEN : extractErrorMessage(e, 'Those keys did not work. Pick others.') })
      bindHotkeys()
    } finally {
      setSaving(false)
      stop()
    }
  }, [config.kind, flashSaved, stop])

  useEffect(() => {
    if (!listening) return
    let combo: string[] | null = null
    const onDown = (e: KeyboardEvent) => {
      e.preventDefault()
      e.stopPropagation()
      // Escape backs out of the edit; it is never part of a shortcut.
      if (e.key === 'Escape') { cancel(); return }
      if (e.repeat) return
      const modifiers = heldModifiers(e)
      if (MODIFIERS[e.key]) {
        if (!combo) setPressed(modifiers)
        return
      }
      const keys = [...modifiers, getKeyName(e)]
      setPressed(keys)
      combo = modifiers.length > 0 ? keys : null
      setHint(combo ? '' : 'Add Ctrl, Alt or Shift to that key.')
    }
    // Saved once the modifiers are up: bound any sooner, the press would fire it.
    // The other key's release may never come, as when the desktop takes the press.
    const onUp = (e: KeyboardEvent) => {
      e.preventDefault()
      e.stopPropagation()
      if (heldModifiers(e).length > 0) return
      if (combo) { setListening(false); void save(combo) }
      else setPressed([])
    }
    const onOutside = (e: MouseEvent) => {
      if (!cardRef.current?.contains(e.target as Node)) cancel()
    }
    window.addEventListener('keydown', onDown, true)
    window.addEventListener('keyup', onUp, true)
    document.addEventListener('mousedown', onOutside)
    return () => {
      window.removeEventListener('keydown', onDown, true)
      window.removeEventListener('keyup', onUp, true)
      document.removeEventListener('mousedown', onOutside)
    }
  }, [listening, cancel, save])

  const remove = async () => {
    try {
      const { rev } = await commands.setHotkey(config.kind, null)
      await mirrored(rev)
    } catch (e: unknown) {
      toastError(e, `Failed to remove the ${hotkeyName}.`)
    }
  }

  const editing = listening || saving
  const current = currentHotkey?.split('+') ?? null
  const keys = pressed.length > 0 ? pressed : listening ? null : refused?.keys ?? current
  const problem = editing ? '' : refused?.why ?? (inactive ? TAKEN : '')
  const retry = editing ? null : refused ? (refused.taken ? refused.keys : null) : inactive ? current : null

  return (
    <div ref={cardRef} data-setting={config.title} className="flex flex-1 items-center gap-3 px-4 py-2.5">
      <span className={`grid size-8 shrink-0 place-items-center rounded-[10px] ${currentHotkey ? 'bg-accent-soft text-accent-ink' : 'bg-field text-muted ring-1 ring-line-soft ring-inset'}`}>
        <Icon size={16} weight="bold" />
      </span>

      <span className="min-w-0 flex-1">
        <span className="block text-sm font-semibold text-fg">{config.title}</span>
        <span role="status" className={cn('block h-4 text-xs leading-4', problem ? 'text-danger' : hint ? 'text-warning' : 'text-muted')}>
          {problem || hint || (listening ? 'Let go to save. Esc cancels.' : config.description)}
        </span>
      </span>

      <span className="relative block w-50 shrink-0">
        <button
          type="button"
          onClick={startListening}
          aria-label={`${currentHotkey ? 'Change' : 'Set'} ${hotkeyName}`}
          className={cn(
            // Its own edge is the focus ring.
            'flex h-10 w-full cursor-pointer items-center gap-1 rounded-lg px-2.5 ring-1 ring-inset transition focus-visible:outline-none focus-visible:ring-accent',
            editing ? 'bg-accent-soft ring-accent' : problem ? 'bg-danger-soft ring-danger/40 hover:ring-danger' : 'bg-field ring-line-soft hover:ring-muted',
          )}
        >
          {keys ? <HotkeyKeys keys={keys} /> : listening ? (
            <span className="flex items-center gap-1.5 text-xs font-semibold text-accent-ink">
              <RecordIcon size={14} weight="fill" />Press the keys
            </span>
          ) : <span className="text-xs text-muted">Click to set</span>}
        </button>

        <span className="absolute inset-y-0 right-2.5 flex items-center gap-1.5">
          {saving ? <CircleNotchIcon size={14} weight="bold" className="mr-0.5 animate-spin text-accent-ink" />
            : saved ? <CheckIcon size={14} weight="bold" className="mr-0.5 text-success" aria-label="Saved" />
              : (
                <>
                  {retry && (
                    <IconButton size="xs" aria-label="Try these keys again" data-tip="Try again" data-tip-align="end" onClick={() => void save(retry)}>
                      <ArrowsClockwiseIcon size={12} weight="bold" />
                    </IconButton>
                  )}
                  {listening || refused ? (
                    <IconButton tone="danger" size="xs" aria-label="Cancel" onClick={cancel}><XIcon size={12} weight="bold" /></IconButton>
                  ) : currentHotkey ? (
                    <IconButton tone="danger" size="xs" aria-label={`Remove ${hotkeyName}`} onClick={() => void remove()}><XIcon size={12} weight="bold" /></IconButton>
                  ) : (
                    <IconButton tone="outlined" size="sm" aria-label={`Record ${hotkeyName}`} onClick={startListening} className="-mr-0.5">
                      <RecordIcon size={12} weight="bold" />
                    </IconButton>
                  )}
                </>
              )}
        </span>
      </span>
    </div>
  )
}

const HOTKEY_CONFIGS: HotkeyConfig[] = [
  { kind: 'pushToTalk', title: 'Recording', description: 'Hold, speak, let go.', icon: KeyboardIcon },
  { kind: 'dictation', title: 'Dictation', description: 'Start or pause, hands-free.', icon: MicrophoneIcon },
  { kind: 'dictationCommit', title: 'Finish dictation', description: 'Save and paste.', icon: FloppyDiskIcon },
]

export function HotkeySection() {
  const hotkeys = useSlice('settings', settings => settings.hotkeys)
  const bound = useSlice('hotkeys', granted => granted)

  return (
    <div className="flex flex-1 flex-col divide-y divide-line-soft rounded-2xl bg-panel ring-1 ring-line-soft ring-inset">
      {HOTKEY_CONFIGS.map(config => {
        const saved = hotkeys[config.kind]
        const inactive = saved !== null && bound[config.kind] !== saved
        return <HotkeyCard key={config.kind} config={config} currentHotkey={saved} inactive={inactive} />
      })}
    </div>
  )
}
