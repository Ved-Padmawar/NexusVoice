import { useRef, type ReactNode, type RefObject } from 'react'
import { ChatTeardropTextIcon, ClosedCaptioningIcon, ShapesIcon, TextAaIcon, WaveformIcon } from '@phosphor-icons/react'
import { Segmented } from '../../shared/ui/Segmented'
import { Switch } from '../../shared/ui/Switch'
import { Tile } from '../../shared/ui/Tile'
import { cn } from '../../shared/utils'
import type { PillLook, PillSettings } from '../../shared/types'
import {
  DISPLAY_VOICES, ISLAND_VOICES, ORB_VOICES, PILL_LOOKS, PLACEMENTS, SHAPE_BOX, TRANSCRIPT_SIZES, WAVEFORM_STYLES, type Option,
} from '../../pill/looks'
import { pillThemeDef } from '../../pill/pillThemes'
import { CARD_W } from '../../pill/usePillGeometry'
import { LivePreview, PillPreview, RowPreview } from './pillPreviews'
import { PillWhenIdleSection } from './PillWhenIdleSection'
import { usePillSetting, usePillShown, type PillValue } from './queries'
import { Section, SettingRow } from './SettingRow'
import { usePreviewLevels } from './usePreviewLevels'
import { useSampleWords } from './useSampleWords'

type PreviewProps = { pill: PillSettings; levelsRef: RefObject<number[]> }

const Note = ({ children }: { children: ReactNode }) => <p className="text-xs text-pretty text-muted">{children}</p>

/** The pill as it is set up, as large as its room allows. */
function BigPreview({ pill, levelsRef }: PreviewProps) {
  useSampleWords()
  const live = pill.liveTranscript
  const bubble = live && (pill.look === 'capsule' ? pill.transcriptPlacement === 'bubble' : pill.look !== 'island')
  const width = live ? CARD_W : SHAPE_BOX[pill.look].w
  return (
    <div className="m-4 grid h-54 place-items-center overflow-hidden rounded-xl shadow-(--shadow-sm) ring-1 ring-line ring-inset @3xl:mr-0 @3xl:h-auto" style={{ background: pillThemeDef(pill.theme).stage }}>
      {/* A bubble hangs above its shape, so the two together look centred only when shifted down. */}
      <div style={bubble ? { translate: '0 36px', zoom: 0.8 } : { zoom: Math.min(1.25, 245 / width) }}>
        {live ? <LivePreview pill={pill} levelsRef={levelsRef} /> : <PillPreview pill={pill} levelsRef={levelsRef} />}
      </div>
    </div>
  )
}

/** How each shape's voices share the same room, and how large each is drawn. */
const VOICE_GRID: Record<PillLook, { grid: string; zoom: number }> = {
  capsule: { grid: 'grid-cols-5 grid-rows-2', zoom: 0.75 },
  orb: { grid: 'grid-cols-2 grid-rows-2', zoom: 1.35 },
  island: { grid: 'grid-cols-2 grid-rows-2', zoom: 1.2 },
  display: { grid: 'grid-cols-2 grid-rows-1', zoom: 1.7 },
}

type VoiceKind = 'waveformStyle' | 'orbVoice' | 'islandVoice' | 'displayVoice'

function VoicePicker<K extends VoiceKind>({ kind, options, pill, levelsRef }: PreviewProps & { kind: K; options: Option<PillValue<K>>[] }) {
  const [voice, choose] = usePillSetting(kind)
  const { grid, zoom } = VOICE_GRID[pill.look]
  const { stage } = pillThemeDef(pill.theme)
  return (
    <div role="radiogroup" aria-label="Waveform" className={cn('grid h-51 gap-x-3 gap-y-2.5 px-4 pt-1 pb-3', grid)}>
      {options.map(({ value, label }) => (
        <Tile key={value} label={label} checked={voice === value} onPick={() => { void choose(value) }}>
          <span className="grid place-items-center" style={{ background: stage }}>
            <span style={{ zoom }}><RowPreview pill={{ ...pill, [kind]: value }} levelsRef={levelsRef} /></span>
          </span>
        </Tile>
      ))}
    </div>
  )
}

function ShapeRow({ look }: { look: PillLook }) {
  const [, choose] = usePillSetting('look')
  return (
    <SettingRow icon={<ShapesIcon size={16} weight="bold" />} title="Shape" description={<Note>The body of the pill.</Note>}>
      <Segmented aria-label="Shape" value={look} options={PILL_LOOKS} onChange={(v) => { void choose(v) }} />
    </SettingRow>
  )
}

function LiveTranscriptRow() {
  const [live, choose] = usePillSetting('liveTranscript')
  return (
    <SettingRow
      icon={<ClosedCaptioningIcon size={16} weight="bold" />}
      title="Live transcript"
      tip="A large model on modest hardware may lag behind your voice."
      description={<Note>The words show in the pill as they’re heard.</Note>}
    >
      <Switch checked={live} onChange={(on) => { void choose(on) }} aria-label="Live transcript" />
    </SettingRow>
  )
}

function placementNote(look: PillLook) {
  if (look === 'capsule') return 'In the pill itself, or a bubble above it.'
  if (look === 'island') return 'In the island, in place of the waveform.'
  return `In a bubble above the ${look}.`
}

function PlacementRow({ look }: { look: PillLook }) {
  const [placement, choosePlacement] = usePillSetting('transcriptPlacement')
  return (
    <SettingRow
      icon={<ChatTeardropTextIcon size={16} weight="bold" />}
      title="Where the words show"
      description={<Note>{placementNote(look)}</Note>}
    >
      {/* The other shapes have one place each: Orb's and Display's is the bubble. */}
      <Segmented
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
      icon={<TextAaIcon size={16} weight="bold" />}
      title="Text size"
      description={<Note>For the live transcript.</Note>}
    >
      <Segmented aria-label="Text size" value={size} options={TRANSCRIPT_SIZES} onChange={(v) => { void chooseSize(v) }} />
    </SettingRow>
  )
}

export function PillPage() {
  const pill = usePillShown()
  const lookRef = useRef<HTMLDivElement>(null)
  const levelsRef = usePreviewLevels(lookRef)
  const preview = { pill, levelsRef }

  return (
    <>
      <Section title="Look">
        <div ref={lookRef} className="grid rounded-2xl bg-panel ring-1 ring-line-soft ring-inset @3xl:grid-cols-[1fr_1.7fr]">
          <BigPreview {...preview} />
          <div className="min-w-0 divide-y divide-line-soft">
            <ShapeRow look={pill.look} />
            <div className="pt-1">
              <SettingRow icon={<WaveformIcon size={16} weight="bold" />} title="Waveform" description={<Note>How your voice moves inside it.</Note>} />
              {pill.look === 'capsule' && <VoicePicker kind="waveformStyle" options={WAVEFORM_STYLES} {...preview} />}
              {pill.look === 'orb' && <VoicePicker kind="orbVoice" options={ORB_VOICES} {...preview} />}
              {pill.look === 'island' && <VoicePicker kind="islandVoice" options={ISLAND_VOICES} {...preview} />}
              {pill.look === 'display' && <VoicePicker kind="displayVoice" options={DISPLAY_VOICES} {...preview} />}
            </div>
          </div>
        </div>
      </Section>
      <Section title="Behaviour">
        {/* Two by two: the rows of both columns share their heights. */}
        <div className="grid rounded-2xl bg-panel ring-1 ring-line-soft ring-inset *:border-line-soft *:not-last:border-b @3xl:grid-cols-2 @3xl:*:odd:border-r @3xl:*:nth-3:border-b-0">
          <LiveTranscriptRow />
          <PlacementRow look={pill.look} />
          <PillWhenIdleSection />
          <TranscriptSizeRow />
        </div>
      </Section>
    </>
  )
}
