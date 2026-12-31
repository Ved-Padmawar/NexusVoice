import { InfinityIcon, TimerIcon } from '@phosphor-icons/react'
import { commands } from '../../shared/bindings'
import { toastError } from '../../shared/toastError'
import { Select, type SelectOption } from '../../shared/ui/Select'
import { useSetting } from './queries'
import type { ModelUnload } from '../../shared/types'

const TIMER = <TimerIcon size={14} weight="fill" />

const OPTIONS: SelectOption<ModelUnload>[] = [
  { value: 'never', label: 'Never', icon: <InfinityIcon size={14} weight="bold" /> },
  { value: 'after2Minutes', label: '2 min', icon: TIMER },
  { value: 'after5Minutes', label: '5 min', icon: TIMER },
  { value: 'after10Minutes', label: '10 min', icon: TIMER },
  { value: 'after15Minutes', label: '15 min', icon: TIMER },
  { value: 'after1Hour', label: '1 hour', icon: TIMER },
]

const saveUnload = (policy: ModelUnload) => commands.setModelUnload(policy)
const saveFailed = (e: unknown) => toastError(e, 'Could not save the unload setting')

/** When an idle model is unloaded to free memory; the next recording reloads it. */
export function ModelUnloadSelect() {
  const [policy, choose] = useSetting('modelUnload', saveUnload, saveFailed)
  return (
    <span className="block w-28 shrink-0">
      <Select
        value={policy}
        options={OPTIONS}
        onChange={(v) => { if (v !== policy) choose(v) }}
        aria-label="Unload when idle"
        className="h-8"
      />
    </span>
  )
}
