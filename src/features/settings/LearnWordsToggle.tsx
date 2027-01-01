import { GraduationCapIcon } from '@phosphor-icons/react'
import { commands } from '../../shared/bindings'
import { toastError } from '../../shared/toastError'
import { Switch } from '../../shared/ui/Switch'
import { SettingRow } from './SettingRow'
import { useSetting } from './queries'

const saveLearnWords = (learn: boolean) => commands.setLearnWords(learn)
const saveFailed = (e: unknown) => toastError(e, 'Could not save the setting')

export function LearnWordsToggle() {
  const [learn, choose] = useSetting('learnWords', saveLearnWords, saveFailed)

  return (
    <SettingRow
      icon={<GraduationCapIcon size={16} weight="bold" />}
      title="Learn from your corrections"
      tip="After a paste, NexusVoice watches that text box for up to a minute. Fix a misheard name there and it goes into your dictionary. Nothing it reads leaves this PC, and it skips password fields. English only, and not every app lets its text be read."
      description={<p className="text-xs text-muted">Adds names you fix to the dictionary.</p>}
    >
      <Switch checked={learn} onChange={choose} aria-label="Learn from your corrections" />
    </SettingRow>
  )
}
