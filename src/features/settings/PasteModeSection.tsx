import { ClipboardTextIcon, CopyIcon, KeyboardIcon, MagicWandIcon, TerminalWindowIcon } from '@phosphor-icons/react'
import { commands } from '../../shared/bindings'
import { toastError } from '../../shared/toastError'
import { isWindows } from '../../shared/platform'
import { Select, type SelectOption } from '../../shared/ui/Select'
import { SettingRow } from './SettingRow'
import { useSetting } from './queries'
import type { PasteMode } from '../../shared/types'

const MODES: (SelectOption<PasteMode> & { about: string })[] = [
  { value: 'auto', label: 'Auto', icon: <MagicWandIcon size={14} weight="fill" />, about: 'Ctrl+Shift+V in terminals, Ctrl+V everywhere else.' },
  { value: 'ctrlV', label: 'Ctrl+V', icon: <ClipboardTextIcon size={14} weight="fill" />, about: 'The usual paste. Most apps.' },
  { value: 'ctrlShiftV', label: 'Ctrl+Shift+V', icon: <TerminalWindowIcon size={14} weight="fill" />, about: 'Terminals, and pasting without formatting.' },
  { value: 'shiftInsert', label: 'Shift+Insert', icon: <KeyboardIcon size={14} weight="fill" />, about: 'Older apps and some terminals.' },
  { value: 'copyOnly', label: 'Copy only', icon: <CopyIcon size={14} weight="fill" />, about: 'Puts the transcript on the clipboard. You paste it.' },
]

const TIP = MODES.map(m => `${m.label}: ${m.about}`).join('\n')

const savePasteMode = (mode: PasteMode) => commands.setPasteMode(mode)
const saveFailed = (e: unknown) => toastError(e, 'Could not save the paste setting')

/** How the transcript gets into the focused app. Only the Windows clipboard
 *  route has a choice: macOS always sends Cmd+V and Linux types the text. */
export function PasteModeSection() {
  const [mode, choose] = useSetting('pasteMode', savePasteMode, saveFailed)

  if (!isWindows) return null

  return (
    <SettingRow
      icon={<ClipboardTextIcon size={16} weight="bold" />}
      title="Paste with"
      tip={TIP}
      description={<p className="text-xs text-pretty text-muted">How it gets into your app.</p>}
    >
      <div className="w-40 shrink-0">
        <Select
          value={mode}
          options={MODES}
          onChange={(v) => { if (v !== mode) choose(v) }}
          aria-label="Paste with"
        />
      </div>
    </SettingRow>
  )
}
