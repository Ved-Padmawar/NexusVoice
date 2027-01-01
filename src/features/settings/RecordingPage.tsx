import { CleanSpeechToggle } from './CleanSpeechToggle'
import { FormattingToggle } from './FormattingToggle'
import { HotkeySection } from './HotkeySection'
import { LearnWordsToggle } from './LearnWordsToggle'
import { MicrophoneSection } from './MicrophoneSection'
import { MicWhenIdleSection } from './MicWhenIdleSection'
import { PasteModeSection } from './PasteModeSection'
import { SavedAudioSection } from './SavedAudioSection'
import { Section, SettingsCard } from './SettingRow'
import { StartSoundToggle } from './StartSoundToggle'
import { TextInjectionSection } from './TextInjectionSection'

export function RecordingPage() {
  return (
    <>
      <div className="grid gap-x-3.5 gap-y-6 @3xl:grid-cols-2">
        <Section title="Shortcuts" note="Click the keys to change them"><HotkeySection /></Section>
        <Section title="Text" note="Before it is pasted">
          <SettingsCard className="flex-1">
            <CleanSpeechToggle />
            <FormattingToggle />
            <LearnWordsToggle />
            <PasteModeSection />
            <TextInjectionSection />
          </SettingsCard>
        </Section>
      </div>
      <Section title="Microphone">
        <SettingsCard>
          <MicrophoneSection />
          <MicWhenIdleSection />
          <StartSoundToggle />
        </SettingsCard>
      </Section>
      <Section title="History"><SavedAudioSection /></Section>
    </>
  )
}
