import { EyeSlashIcon } from '@phosphor-icons/react'
import { Select } from '../../shared/ui/Select'
import { SettingRow } from './SettingRow'
import { usePillSetting } from './queries'
import type { PillWhenIdle } from '../../shared/types'

const OPTIONS: { value: PillWhenIdle; label: string }[] = [
  { value: 'show', label: 'Keep showing' },
  { value: 'hide', label: 'Hide' },
  { value: 'linger', label: 'Hide after 3 s' },
]

export function PillWhenIdleSection() {
  const [whenIdle, choose] = usePillSetting('whenIdle')

  return (
    <SettingRow
      icon={<EyeSlashIcon size={16} weight="duotone" />}
      title="Pill when not recording"
      description={<p className="text-xs text-pretty text-muted">A hidden pill comes back when you press your shortcut.</p>}
    >
      <div className="w-40 shrink-0">
        <Select
          value={whenIdle}
          options={OPTIONS}
          onChange={(v) => { if (v !== whenIdle) void choose(v) }}
          aria-label="Pill when not recording"
        />
      </div>
    </SettingRow>
  )
}
