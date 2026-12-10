import { memo } from 'react'
import { FloppyDiskIcon, ListChecksIcon, SpeakerHighIcon } from '@phosphor-icons/react'
import { toast } from 'sonner'
import { commands, type Committed } from '../shared/bindings'
import { extractErrorMessage } from '../shared/errors'
import { Modal, ModalClose } from '../shared/ui/Modal'
import { Switch } from '../shared/ui/Switch'
import { useSlice } from '../app/mirror'
import { useChoice } from '../app/useChoice'
import { SettingRow, SettingsCard } from '../features/settings/SettingRow'
import { DiarizerList } from './DiarizerList'

const saveFailed = (e: unknown) => toast.error(extractErrorMessage(e, 'Could not save the setting'))

function MeetingSwitch({ field, save, label }: {
  field: 'systemAudio' | 'summary' | 'keepAudio'
  save: (on: boolean) => Promise<Committed>
  label: string
}) {
  const saved = useSlice('settings', settings => settings.meetings[field])
  const { pending, choose } = useChoice('settings', `meetings.${field}`, save, saveFailed)
  return <Switch aria-label={label} checked={pending?.value ?? saved} onChange={choose} />
}

/** Always mounted, like every modal, so it is memoized: the window shell
 *  redraws on each meeting change, and a closed modal has nothing to update. */
export const MeetingSettings = memo(function MeetingSettings({ open, onClose }: { open: boolean; onClose: () => void }) {
  const systemAudioSupported = useSlice('settings', settings => settings.systemAudioSupported)
  return (
    <Modal open={open} onClose={onClose} aria-labelledby="meeting-settings-title" className="max-h-128 w-170 min-[960px]:max-h-160">
      <div className="flex shrink-0 items-center justify-between px-6 pt-5 pb-3">
        <h2 id="meeting-settings-title" className="text-md font-semibold tracking-tight text-fg">Meeting settings</h2>
        <ModalClose onClick={onClose} />
      </div>
      <div className="flex min-h-0 flex-1 flex-col gap-5 overflow-y-auto overscroll-none px-6 pb-6">
        <section>
          <h3 className="mb-2 text-[13px] font-semibold text-fg-2">Speaker model</h3>
          <DiarizerList />
        </section>
        <SettingsCard>
          {systemAudioSupported && (
            <SettingRow icon={<SpeakerHighIcon size={16} />} title="Record computer audio" description={<p className="text-xs text-muted">Capture the other side of a call along with your microphone.</p>}>
              <MeetingSwitch field="systemAudio" save={commands.setMeetingSystemAudio} label="Record computer audio" />
            </SettingRow>
          )}
          <SettingRow icon={<ListChecksIcon size={16} />} title="Write a summary" description={<p className="text-xs text-muted">Uses the smart formatting connection from the main window.</p>}>
            <MeetingSwitch field="summary" save={commands.setMeetingSummary} label="Write a summary" />
          </SettingRow>
          <SettingRow icon={<FloppyDiskIcon size={16} />} title="Keep meeting audio" description={<p className="text-xs text-muted">Keep the recording to replay it from the transcript.</p>}>
            <MeetingSwitch field="keepAudio" save={commands.setMeetingKeepAudio} label="Keep meeting audio" />
          </SettingRow>
        </SettingsCard>
      </div>
    </Modal>
  )
})
