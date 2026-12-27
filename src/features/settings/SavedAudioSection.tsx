import { useState } from 'react'
import { MinusIcon, PlusIcon, WaveformIcon } from '@phosphor-icons/react'
import { toast } from 'sonner'
import { commands } from '../../shared/bindings'
import { toastError } from '../../shared/toastError'
import { cn, formatBytes } from '../../shared/utils'
import { useSlice } from '../../shared/mirror'
import { useChoice } from '../../shared/useChoice'
import { Switch } from '../../shared/ui/Switch'
import { Button } from '../../shared/ui/Button'
import { IconButton } from '../../shared/ui/IconButton'
import { useImporting } from '../history/jobs'
import { DeleteFiles, SettingRow, SettingsCard } from './SettingRow'

const MIN_KEEP = 1
const MAX_KEEP = 100

const saveEnabled = (value: boolean) => commands.setSavedAudio({ kind: 'enabled', value })
const saveKeep = (value: number) => commands.setSavedAudio({ kind: 'keep', value })
const saveFailed = (e: unknown) => toastError(e, 'Could not save the audio setting')

/** Whether History entries keep their audio for replay and re-transcribing, and for how many. */
export function SavedAudioSection() {
  const saved = useSlice('settings', settings => settings.savedAudio)
  const enabledPick = useChoice('settings', 'savedAudio.enabled', saveEnabled, saveFailed)
  const keepPick = useChoice('settings', 'savedAudio.keep', saveKeep, saveFailed)
  // Mirrors Rust, which won't clear while imported files still need their audio.
  const importing = useImporting()

  const shown = {
    enabled: enabledPick.pending?.value ?? saved.enabled,
    keep: keepPick.pending?.value ?? saved.keep,
  }
  const { bytes: remaining, cleanupFailed } = useSlice('savedAudio', status => status)
  const [retrying, setRetrying] = useState(false)

  const retry = async () => {
    setRetrying(true)
    try {
      await commands.retrySavedAudioCleanup()
    } catch (e) {
      toastError(e, 'Could not finish the saved audio cleanup')
    } finally {
      setRetrying(false)
    }
  }

  const clear = () => {
    commands.clearSavedAudio()
      .then(({ deleted, kept }) => {
        if (!deleted) toast.info(kept ? 'Pinned entries keep their audio. Unpin one to delete it.' : 'There is no saved audio to delete.')
        else toast.success(kept ? 'Saved audio deleted. Pinned entries keep theirs.' : 'Saved audio deleted')
      })
      .catch((e: unknown) => toastError(e, 'Could not delete the saved audio'))
  }

  return (
    <SettingsCard>
      <SettingRow
        icon={<WaveformIcon size={16} weight="bold" />}
        title="Saved audio"
        tip="Lets you replay or re-transcribe an entry from History. Dictations and imported files share the limit. Stored as WAV, about 1.9 MB a minute. Pinned entries always keep theirs, and a file still being transcribed keeps its audio until it finishes, even with this off."
        description={
          <p className="text-xs text-muted tabular-nums">
            {shown.enabled ? `Last ${shown.keep} entries · ${formatBytes(remaining)}` : remaining ? `Off · ${formatBytes(remaining)} still saved` : 'Off'}
          </p>
        }
        below={cleanupFailed && (
          <div role="status" className="flex items-center justify-between gap-2 text-xs text-muted">
            <p>Your audio setting is saved. Some recordings couldn't be removed.</p>
            <Button size="sm" variant="outline" disabled={retrying} onClick={() => void retry()}>Retry cleanup</Button>
          </div>
        )}
      >
        {/* Before the stepper: hidden, it leaves room at the edge, not a gap. */}
        <DeleteFiles
          label="Delete recordings"
          tip={importing ? 'Wait for the files being transcribed' : undefined}
          disabled={importing}
          hidden={!shown.enabled && !remaining}
          onClick={clear}
        />
        <span
          className={cn('inline-flex shrink-0 items-center rounded-lg bg-field ring-1 ring-line-soft transition-opacity ring-inset', !shown.enabled && 'pointer-events-none opacity-40')}
          data-tip="How many recent entries keep their audio"
          data-tip-align="end"
        >
          <IconButton aria-label="Fewer" disabled={shown.keep <= MIN_KEEP} onClick={() => keepPick.choose(shown.keep - 1)}>
            <MinusIcon size={11} weight="bold" />
          </IconButton>
          <b className="w-7 text-center text-sm font-semibold text-fg tabular-nums">{shown.keep}</b>
          <IconButton aria-label="More" disabled={shown.keep >= MAX_KEEP} onClick={() => keepPick.choose(shown.keep + 1)}>
            <PlusIcon size={11} weight="bold" />
          </IconButton>
        </span>
        <Switch
          aria-label="Saved audio"
          checked={shown.enabled}
          onChange={enabledPick.choose}
        />
      </SettingRow>
    </SettingsCard>
  )
}
