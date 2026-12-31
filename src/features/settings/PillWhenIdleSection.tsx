import { EyeIcon, EyeSlashIcon, TimerIcon } from '@phosphor-icons/react'
import { Select, type SelectOption } from '../../shared/ui/Select'
import { SettingRow } from './SettingRow'
import { usePillSetting } from './queries'
import type { PillWhenIdle } from '../../shared/types'

const OPTIONS: SelectOption<PillWhenIdle>[] = [
  { value: 'show', label: 'Keep showing', icon: <EyeIcon size={14} weight="fill" /> },
  { value: 'hide', label: 'Hide', icon: <EyeSlashIcon size={14} weight="fill" /> },
  { value: 'linger', label: 'Hide after 3 s', icon: <TimerIcon size={14} weight="fill" /> },
]

export function PillWhenIdleSection() {
  const [whenIdle, choose] = usePillSetting('whenIdle')

  return (
    <SettingRow
      icon={<EyeSlashIcon size={16} weight="bold" />}
      title="Pill when not recording"
      description={<p className="text-xs text-pretty text-muted">Your shortcut brings a hidden pill back.</p>}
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
