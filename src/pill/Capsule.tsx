import { useEffect, useRef, type CSSProperties, type MouseEvent, type Ref, type RefObject } from 'react'
import { WaveformCanvas } from '../shared/ui/WaveformCanvas'
import { subscribeLive, subscribeWhileVisible } from '../shared/frameClock'
import { BARS } from '../shared/waveform'
import type { PillSettings } from '../shared/types'
import { CAPSULE_WIDTH, SHAPE_BOX, isDictation as isDictationState, type PillState } from './looks'
import { cssEase } from './cssEase'
import { Brand, CommitControl, LiveText, MicIcon, PauseControl, Spinner } from './parts'
import { pillThemeDef } from './pillThemes'
import { CARD_W } from './usePillGeometry'

type Levels = RefObject<number[]>

/** The capsule's box, from usePillGeometry in the pill window. `roomy` lays
 *  it out as the transcript card; `expanded` is false while the card closes. */
type CapsuleFrame = { roomy: boolean; expanded: boolean; width: number; height: number; radius: number }

const capsuleFrame = (state: PillState): CapsuleFrame => ({
  roomy: false, expanded: false, width: CAPSULE_WIDTH[state], height: SHAPE_BOX.capsule.h, radius: SHAPE_BOX.capsule.h / 2,
})

const BAR_SLOTS = Array.from({ length: BARS }, (_, i) => i)
const BAR_MIN_H = 3
const BAR_MAX_H = 16
const BAR_EASE_SECONDS = 0.08

const slotClass = (dictation: boolean) => `pill__waveform pill__wave-slot${dictation ? ' pill__waveform--dictation' : ''}`

/** DOM bars, eased to each new level here: a CSS transition restyles them at
 *  the display's full rate, about twice the CPU on a 120 Hz screen. */
function Bars({ levelsRef, dictation, preview }: { levelsRef: Levels; dictation: boolean; preview: boolean }) {
  const slotRef = useRef<HTMLDivElement | null>(null)

  useEffect(() => {
    const slot = slotRef.current
    if (!slot) return
    const easeSeconds = window.matchMedia('(prefers-reduced-motion: reduce)').matches ? 0 : BAR_EASE_SECONDS
    const bars = BAR_SLOTS.map((i) => ({
      element: slot.children[i] as HTMLElement, height: BAR_MIN_H, from: BAR_MIN_H, to: BAR_MIN_H, elapsed: 0,
    }))
    const draw = (dt: number) => {
      bars.forEach((bar, i) => {
        bar.elapsed += dt
        const height = bar.elapsed < easeSeconds
          ? bar.from + (bar.to - bar.from) * cssEase(bar.elapsed / easeSeconds)
          : bar.to
        if (height !== bar.height) {
          bar.height = height
          bar.element.style.height = `${height}px`
        }
        const to = Math.round(BAR_MIN_H + (BAR_MAX_H - BAR_MIN_H) * (levelsRef.current[i] ?? 0))
        if (to !== bar.to) Object.assign(bar, { from: height, to, elapsed: 0 })
      })
    }
    return preview ? subscribeWhileVisible(slot, draw, subscribeLive) : subscribeLive(draw)
  }, [levelsRef, preview])

  return (
    <div ref={slotRef} className={slotClass(dictation)}>
      {BAR_SLOTS.map((i) => <span key={i} className="pill__bar" style={{ height: BAR_MIN_H }} />)}
    </div>
  )
}

function Waveform({ pill, levelsRef, width, dictation, preview }: {
  pill: PillSettings
  levelsRef: Levels
  width: number
  dictation: boolean
  preview: boolean
}) {
  if (pill.waveformStyle === 'bars') return <Bars levelsRef={levelsRef} dictation={dictation} preview={preview} />
  return (
    <div className={slotClass(dictation)}>
      <WaveformCanvas
        style={pill.waveformStyle}
        width={width}
        height={20}
        levelsRef={levelsRef}
        accent={pillThemeDef(pill.theme).accentRgb}
        idleMotion={preview}
        preview={preview}
      />
    </div>
  )
}

type CapsuleProps = {
  pill: PillSettings
  state: PillState
  levelsRef: Levels
  frame?: CapsuleFrame
  /** False while the pill blooms from its circle, before its contents show. */
  settled?: boolean
  downloadPct?: number | null
  errorMsg?: string
  /** Settings previews: the ~30 fps clock, and faint motion in silence. */
  preview?: boolean
  ref?: Ref<HTMLDivElement>
  textRef?: Ref<HTMLDivElement>
  innerRef?: Ref<HTMLSpanElement>
  onMouseDown?: (e: MouseEvent) => void
  onTogglePause?: () => void
  onCommit?: () => void
}

/** The classic pill, which grows into the transcript card. */
export function Capsule({
  pill, state, levelsRef, frame = capsuleFrame(state), settled = true, downloadPct = null, errorMsg = '', preview = false,
  ref, textRef, innerRef, onMouseDown, onTogglePause, onCommit,
}: CapsuleProps) {
  const { roomy, expanded, width, height, radius } = frame
  const accentRgb = pillThemeDef(pill.theme).accentRgb
  const dictation = isDictationState(state)
  const paused = state === 'dictation-paused'
  const showStrip = settled && state !== 'processing' && state !== 'downloading'
  // Memo fills its canvas to the edge, so it stays narrow to clear the finish button.
  const dictationWidth = pill.waveformStyle === 'memo' ? 42 : 45
  // Remounts with its slot, so a canvas keeps its history through the card's growth.
  const waveform = (inDictation: boolean) => (
    <Waveform pill={pill} levelsRef={levelsRef} width={roomy ? 54 : (inDictation ? dictationWidth : 42)} dictation={inDictation} preview={preview} />
  )

  return (
    <div
      // Keep the outgoing transcript in its card layout until the close
      // finishes. Switching to a flex row during its fade rewraps the text.
      className={`pill pill--${state}${roomy ? ' pill--expanded' : ''}${roomy && !expanded ? ' pill--closing' : ''}`}
      data-pill-theme={pill.theme}
      data-text-size={pill.transcriptSize}
      ref={ref}
      style={{ width, height, borderRadius: radius }}
      onMouseDown={onMouseDown}
      role="status"
      aria-label={`NexusVoice: ${state}`}
    >
      {roomy && (
        <>
          <div className="pill__tide" style={{ background: `linear-gradient(to top, rgba(${accentRgb},0.16), transparent)` }} />
          <div ref={textRef} className="pill__transcript" style={{ '--card-w': `${CARD_W}px` } as CSSProperties}>
            <span ref={innerRef} style={{ display: 'block' }}>
              <LiveText />
              {!paused && <span className="pill__caret" />}
            </span>
          </div>
        </>
      )}

      {showStrip && (
        <div
          className={dictation && !roomy ? 'pill__dictation' : `pill__strip${roomy && !expanded && state === 'idle' ? ' pill__strip--returning' : ''}`}
          aria-label={dictation ? (paused ? 'Dictation paused' : 'Dictation recording') : undefined}
        >
          {(state === 'idle' || state === 'recording' || state === 'error') && <MicIcon />}
          {state === 'idle' && <Brand />}
          {state === 'recording' && (
            <>
              {waveform(false)}
              <span className="pill__hint">Hold to speak</span>
            </>
          )}
          {dictation && (
            <>
              <PauseControl paused={paused} onClick={onTogglePause} />
              {waveform(true)}
              <CommitControl onClick={onCommit} />
            </>
          )}
          {state === 'error' && <span className="pill__error-label" title={errorMsg}>Error</span>}
        </div>
      )}

      {/* Preserve the transcript's bottom inset while its strip fades out. */}
      {roomy && !showStrip && <div className="pill__strip" aria-hidden="true" />}

      {settled && state === 'processing' && <Spinner state={state} accentRgb={accentRgb} />}
      {settled && state === 'downloading' && (
        <>
          <Spinner state={state} accentRgb={accentRgb} />
          <span className="pill__pct">{downloadPct}%</span>
        </>
      )}
    </div>
  )
}
