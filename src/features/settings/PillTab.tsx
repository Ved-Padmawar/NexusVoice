import { memo, type RefObject } from 'react'
import { ChatTeardropTextIcon, ClosedCaptioningIcon, TextAaIcon } from '@phosphor-icons/react'
import { Segmented } from '../../shared/ui/Segmented'
import { Swatch } from '../../shared/ui/Swatch'
import { Switch } from '../../shared/ui/Switch'
import { cn } from '../../shared/utils'
import type { PillLook, PillSettings } from '../../shared/types'
import {
  DISPLAY_VOICES, ISLAND_VOICES, ORB_VOICES, PILL_LOOKS, PLACEMENTS, SHAPE_BOX, TRANSCRIPT_SIZES, WAVEFORM_STYLES, type Option,
} from '../../pill/looks'
import { PILL_THEMES, pillThemeDef, type PillThemeDef } from '../../pill/pillThemes'
import { LivePreview, PillPreview, RowPreview } from './pillPreviews'
import { PillWhenIdleSection } from './PillWhenIdleSection'
import { SettingRow, SettingsCard, SettingsGroup } from './SettingRow'
import { usePillSetting, usePillShown, type PillValue } from './queries'
import { useSampleWords } from './useSampleWords'

type Levels = RefObject<number[]>

const HAIRLINE = 'inset 0 0 0 1px color-mix(in oklab, var(--fg) 25%, transparent)'

/** Same strip as the window swatches. The translucent values sit on the
 *  pill's own ground, which is how they actually appear. */
function PillStrip({ t }: { t: PillThemeDef }) {
  return (
    <span className="flex shrink-0 -space-x-1.5" aria-hidden="true">
      {[t.bg, t.border, t.brand, t.accent].map((c, i) => (
        <span
          key={i}
          className="size-5 rounded-full"
          style={{
            background: `linear-gradient(${c}, ${c}), ${t.bg}`,
            // Glass and Aurora have white dots that would vanish on a light window theme.
            boxShadow: i < 2 ? HAIRLINE : `${HAIRLINE}, 0 0 0 2px var(--panel)`,
          }}
        />
      ))}
    </span>
  )
}

/** The pill floats over other apps, so it is themed apart from the window. */
export const PillThemeSection = memo(function PillThemeSection({ levelsRef }: { levelsRef: Levels }) {
  const pill = usePillShown()
  const [, chooseTheme] = usePillSetting('theme')

  return (
    <SettingsGroup title="Pill theme">
      <div className="flex gap-4 rounded-lg border border-line-soft bg-panel p-4">
        <div
          className="grid w-55 shrink-0 place-items-center rounded-md border border-line-soft shadow-(--shadow-sm)"
          style={{ background: pillThemeDef(pill.theme).stage }}
        >
          <PillPreview pill={pill} levelsRef={levelsRef} />
        </div>
        <div className="grid min-w-0 flex-1 grid-cols-2 gap-1.5">
          {PILL_THEMES.map((t) => (
            <Swatch
              key={t.id}
              inline
              preview={<PillStrip t={t} />}
              label={t.label}
              hint={t.blurb}
              active={pill.theme === t.id}
              onPick={() => { void chooseTheme(t.id) }}
            />
          ))}
        </div>
      </div>
    </SettingsGroup>
  )
})

function ShapeSwitcher({ pill }: { pill: PillSettings }) {
  const [, chooseLook] = usePillSetting('look')
  const theme = pillThemeDef(pill.theme)
  return (
    <div role="radiogroup" aria-label="Shape" className="absolute inset-x-0 top-2 flex gap-4 px-3.5">
      {PILL_LOOKS.map((l) => {
        const on = pill.look === l.id
        return (
          <button
            key={l.id}
            type="button"
            role="radio"
            aria-checked={on}
            title={l.hint}
            onClick={() => { void chooseLook(l.id) }}
            className={cn(
              'relative cursor-pointer py-1.5 text-[12px] font-semibold transition-opacity duration-150',
              on ? 'opacity-100' : 'opacity-55 hover:opacity-85',
            )}
            style={{ color: theme.brand }}
          >
            {l.label}
            <span
              aria-hidden="true"
              className={cn('absolute inset-x-1 bottom-0 h-0.5 rounded-full transition-[scale] duration-200 ease-out', on ? 'scale-x-100' : 'scale-x-0')}
              style={{ background: theme.accent }}
            />
          </button>
        )
      })}
    </div>
  )
}

type VoiceKind = 'waveformStyle' | 'orbVoice' | 'islandVoice' | 'displayVoice'

function VoicePicker<K extends VoiceKind>({ kind, options, pill, levelsRef }: {
  kind: K
  options: Option<PillValue<K>>[]
  pill: PillSettings
  levelsRef: Levels
}) {
  const [voice, choose] = usePillSetting(kind)
  return (
    <div className="grid min-w-0 flex-1 grid-cols-2 content-start gap-1.5">
      {options.map((o) => (
        <Swatch
          key={o.id}
          preview={<RowPreview pill={{ ...pill, [kind]: o.id }} levelsRef={levelsRef} />}
          label={o.label}
          hint={o.hint}
          active={voice === o.id}
          onPick={() => { void choose(o.id) }}
        />
      ))}
    </div>
  )
}

/** The width a shape may fill in the style preview: its 320px less a margin. */
const PREVIEW_ROOM = 288

export const PillTab = memo(function PillTab({ levelsRef }: { levelsRef: Levels }) {
  const pill = usePillShown()

  return (
    <div className="flex flex-col gap-5">
      <SettingsGroup title="Style">
        {/* The preview's height fits the capsule's ten voices beside it, so a
            switch of shape moves nothing. */}
        <div className="flex gap-4 rounded-lg border border-line-soft bg-panel p-4">
          <div
            className="relative grid min-h-56 w-80 shrink-0 place-items-center rounded-md border border-line-soft shadow-(--shadow-sm)"
            style={{ background: pillThemeDef(pill.theme).stage }}
          >
            <ShapeSwitcher pill={pill} />
            <div style={{ scale: Math.min(1.5, PREVIEW_ROOM / SHAPE_BOX[pill.look].w) }}>
              <PillPreview pill={pill} levelsRef={levelsRef} />
            </div>
          </div>

          {pill.look === 'capsule' && <VoicePicker kind="waveformStyle" options={WAVEFORM_STYLES} pill={pill} levelsRef={levelsRef} />}
          {pill.look === 'orb' && <VoicePicker kind="orbVoice" options={ORB_VOICES} pill={pill} levelsRef={levelsRef} />}
          {pill.look === 'island' && <VoicePicker kind="islandVoice" options={ISLAND_VOICES} pill={pill} levelsRef={levelsRef} />}
          {pill.look === 'display' && <VoicePicker kind="displayVoice" options={DISPLAY_VOICES} pill={pill} levelsRef={levelsRef} />}
        </div>
      </SettingsGroup>

      <SettingsGroup title="Behaviour">
        <div className="grid grid-cols-2 gap-5">
          <SettingsCard>
            <LiveTranscriptRow pill={pill} levelsRef={levelsRef} />
          </SettingsCard>
          <SettingsCard>
            <PlacementRow look={pill.look} />
            <TranscriptSizeRow />
            <PillWhenIdleSection />
          </SettingsCard>
        </div>
      </SettingsGroup>
    </div>
  )
})

function LiveTranscriptRow({ pill, levelsRef }: { pill: PillSettings; levelsRef: Levels }) {
  const [, chooseLiveTranscript] = usePillSetting('liveTranscript')
  return (
    <SettingRow
      icon={<ClosedCaptioningIcon size={16} weight="duotone" />}
      title="Live transcript"
      tip="A large model on modest hardware may lag behind your voice."
      description={<p className="text-xs text-pretty text-muted">The words show in the pill as they're heard.</p>}
      below={<TranscriptPreview pill={pill} levelsRef={levelsRef} />}
    >
      <Switch checked={pill.liveTranscript} onChange={(on) => { void chooseLiveTranscript(on) }} aria-label="Live transcript" />
    </SettingRow>
  )
}

function TranscriptPreview({ pill, levelsRef }: { pill: PillSettings; levelsRef: Levels }) {
  useSampleWords()
  return (
    <div
      aria-hidden="true"
      className={cn('relative h-40 overflow-hidden rounded-lg border border-line-soft transition-opacity', !pill.liveTranscript && 'opacity-50')}
      style={{ background: pillThemeDef(pill.theme).stage }}
    >
      {/* Anchored to the foot of a fixed box, so the card grows upward and
          moves nothing; at 75% the tallest card fits. */}
      <div className="absolute inset-x-0 bottom-3 flex origin-bottom scale-75 justify-center">
        <LivePreview pill={pill} levelsRef={levelsRef} />
      </div>
    </div>
  )
}

/** The capsule has a choice; the other shapes one place each. */
function placementNote(look: PillLook) {
  if (look === 'capsule') return 'The pill opens into a card, or a bubble floats above it.'
  if (look === 'island') return 'In the island, in place of the waveform.'
  return `In a bubble above the ${look}.`
}

function PlacementRow({ look }: { look: PillLook }) {
  const [placement, choosePlacement] = usePillSetting('transcriptPlacement')
  return (
    <SettingRow
      icon={<ChatTeardropTextIcon size={16} weight="duotone" />}
      title="Where the words show"
      description={<p className="text-xs text-pretty text-muted">{placementNote(look)}</p>}
    >
      {/* The other shapes have one place each: Orb's and Display's is the bubble. */}
      <Segmented
        size="sm"
        aria-label="Where the words show"
        value={look === 'capsule' ? placement : look === 'island' ? null : 'bubble'}
        options={PLACEMENTS}
        disabled={look !== 'capsule'}
        onChange={(v) => { void choosePlacement(v) }}
      />
    </SettingRow>
  )
}

function TranscriptSizeRow() {
  const [size, chooseSize] = usePillSetting('transcriptSize')
  return (
    <SettingRow
      icon={<TextAaIcon size={16} weight="duotone" />}
      title="Text size"
      description={<p className="text-xs text-pretty text-muted">For the live transcript.</p>}
    >
      <Segmented size="sm" aria-label="Text size" value={size} options={TRANSCRIPT_SIZES} onChange={(v) => { void chooseSize(v) }} />
    </SettingRow>
  )
}
