import { LightningIcon, MicrophoneIcon, MicrophoneSlashIcon, PauseIcon } from '@phosphor-icons/react'
import { commands } from '../../shared/bindings'
import { toastError } from '../../shared/toastError'
import { Select, type SelectOption } from '../../shared/ui/Select'
import { SettingRow } from './SettingRow'
import { useSetting } from './queries'
import type { MicWhenIdle } from '../../shared/types'

const OPTIONS: (SelectOption<MicWhenIdle> & { about: string })[] = [
  { value: 'pause', label: 'Pause', icon: <PauseIcon size={14} weight="fill" />, about: 'Not listening, but ready at once. The microphone icon goes off.' },
  { value: 'keepOpen', label: 'Always on', icon: <MicrophoneIcon size={14} weight="fill" />, about: 'Ready at once. The microphone icon stays on.' },
  { value: 'close', label: 'Close', icon: <MicrophoneSlashIcon size={14} weight="fill" />, about: 'Let go completely. The first word of the next recording may be clipped.' },
]

const TIP = OPTIONS.map(o => `${o.label}: ${o.about}`).join('\n')

const saveWhenIdle = (choice: MicWhenIdle) => commands.setMicWhenIdle(choice)
const saveFailed = (e: unknown) => toastError(e, 'Could not save the microphone setting')

export function MicWhenIdleSection() {
  const [whenIdle, choose] = useSetting('micWhenIdle', saveWhenIdle, saveFailed)

  return (
    <SettingRow
      icon={<LightningIcon size={16} weight="bold" />}
      title="Microphone when not recording"
      tip={TIP}
      description={<p className="text-xs text-pretty text-muted">After 60 seconds without a recording.</p>}
    >
      <div className="w-40 shrink-0">
        <Select
          value={whenIdle}
          options={OPTIONS}
          onChange={(v) => { if (v !== whenIdle) choose(v) }}
          aria-label="Microphone when not recording"
        />
      </div>
    </SettingRow>
  )
}
