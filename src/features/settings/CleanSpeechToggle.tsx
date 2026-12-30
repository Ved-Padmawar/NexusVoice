import { BroomIcon, XIcon } from '@phosphor-icons/react'
import { toast } from 'sonner'
import { useSlice } from '../../shared/mirror'
import { commands } from '../../shared/bindings'
import { toastError } from '../../shared/toastError'
import { Button } from '../../shared/ui/Button'
import { IconButton } from '../../shared/ui/IconButton'
import { Switch } from '../../shared/ui/Switch'
import { DeleteFiles, Progress, SettingRow } from './SettingRow'
import { useSetting } from './queries'

const saveCleanSpeech = (clean: boolean) => commands.setCleanSpeech(clean)
const saveFailed = (e: unknown) => toastError(e, 'Could not save the cleanup setting')

const deleteModel = () => {
  commands.deleteCleanupModel()
    .then(() => toast.success('Cleanup model deleted'))
    .catch((e: unknown) => toastError(e, 'Could not delete the cleanup model'))
}

export function CleanSpeechToggle() {
  const [clean, choose] = useSetting('cleanSpeech', saveCleanSpeech, saveFailed)
  const model = useSlice('cleanup', cleanup => cleanup)
  const downloading = clean && model.state === 'downloading'
  const failed = clean && model.state === 'failed'

  return (
    <SettingRow
      icon={<BroomIcon size={16} weight="bold" />}
      title="Clean up speech"
      tip="A small model on this PC (27 MB) takes out repeated words, false starts and corrections like “at two, no, three”. It works when your language is set to English, or the model only speaks English. Otherwise only sounds like “uh” go."
      description={failed
        ? <p className="truncate text-xs text-danger" title={model.value}>{model.value}</p>
        : downloading
          ? <Progress value={model.value} />
          : <p className="text-xs text-muted">Removes false starts. English only.</p>}
    >
      {model.state === 'ready' && (
        <DeleteFiles
          label="Delete its model"
          tip={clean ? 'Turn this off to delete its model (27 MB)' : 'Delete its model (27 MB)'}
          disabled={clean}
          onClick={deleteModel}
        />
      )}
      {downloading && (
        <IconButton tone="danger" size="sm" aria-label="Cancel download" onClick={() => choose(false)}><XIcon size={12} weight="bold" /></IconButton>
      )}
      {failed && <Button variant="chip" size="sm" onClick={() => choose(true)}>Try again</Button>}
      <Switch checked={clean} onChange={choose} aria-label="Clean up speech" />
    </SettingRow>
  )
}
