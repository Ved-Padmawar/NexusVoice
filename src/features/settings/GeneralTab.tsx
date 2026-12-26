import { memo } from 'react'
import { MicrophoneSection } from './MicrophoneSection'
import { KeepMicOpenToggle } from './KeepMicOpenToggle'
import { ModelUnloadSection } from './ModelUnloadSection'
import { HotkeySection } from './HotkeySection'
import { PasteModeSection } from './PasteModeSection'
import { SavedAudioSection } from './SavedAudioSection'
import { SettingsCard, SettingsGroup } from './SettingRow'
import { TextInjectionSection } from './TextInjectionSection'
import { CleanSpeechToggle } from './CleanSpeechToggle'
import { FormattingToggle } from './FormattingToggle'
import { StartSoundToggle } from './StartSoundToggle'

/** Shortcuts across the top; below, what goes in (left), and what comes out
 *  and what is kept (right). */
export const GeneralTab = memo(function GeneralTab() {
  return (
    <div className="flex flex-col gap-5">
      <SettingsGroup title="Shortcuts">
        <HotkeySection />
      </SettingsGroup>

      <div className="grid grid-cols-2 gap-5">
        <SettingsGroup title="Input">
          <SettingsCard className="flex-1">
            <MicrophoneSection />
            <KeepMicOpenToggle />
            <ModelUnloadSection />
            <StartSoundToggle />
          </SettingsCard>
        </SettingsGroup>

        <div className="flex min-w-0 flex-col gap-5">
          <SettingsGroup title="Output" className="flex-1">
            <SettingsCard className="flex-1">
              <PasteModeSection />
              <CleanSpeechToggle />
              <FormattingToggle />
            </SettingsCard>
          </SettingsGroup>
          <SettingsGroup title="History">
            <SavedAudioSection />
          </SettingsGroup>
        </div>
      </div>

      <TextInjectionSection />
    </div>
  )
})
