import { commands } from '../../shared/bindings'
import { toastError } from '../../shared/toastError'
import { Select } from '../../shared/ui/Select'
import { useSetting } from './queries'
import type { ModelUnload } from '../../shared/types'

const OPTIONS: { value: ModelUnload; label: string }[] = [
  { value: 'never', label: 'Never' },
  { value: 'after2Minutes', label: '2 min' },
  { value: 'after5Minutes', label: '5 min' },
  { value: 'after10Minutes', label: '10 min' },
  { value: 'after15Minutes', label: '15 min' },
  { value: 'after1Hour', label: '1 hour' },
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
        className="h-8 text-xs font-semibold ring-line-soft"
      />
    </span>
  )
}
