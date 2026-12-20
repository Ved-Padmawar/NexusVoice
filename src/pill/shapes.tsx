import { useEffect, useState, type MouseEvent, type ReactNode, type Ref, type RefObject } from 'react'
import type { PillLook, PillSettings } from '../shared/types'
import { fmtClock } from '../shared/utils'
import { BodyCanvas } from './BodyCanvas'
import { CAPSULE_WIDTH, SHAPE_BOX, isDictation, modeOf, type PillState } from './looks'
import { Bubble, CommitControl, LiveText, MicIcon, PauseControl, Spinner } from './parts'
import { pillThemeDef } from './pillThemes'

/** Props every shape but the capsule takes. The capsule, which grows into
 *  the transcript card, is PillApp's own. */
type ShapeProps = {
  pill: PillSettings
  state: PillState
  /** The live transcript is on, the pill is listening, and there are words. */
  live: boolean
  levelsRef: RefObject<number[]>
  /** Settings previews: the ~30 fps clock, and faint motion in silence. */
  preview?: boolean
  onTogglePause?: () => void
  onCommit?: () => void
}

/** The pill in a shape other than the capsule, in a row that holds its
 *  satellites; the row is what the window's hitbox and drag cover. */
export function Shape({ look, ref, onMouseDown, ...props }: ShapeProps & {
  look: Exclude<PillLook, 'capsule'>
  ref?: Ref<HTMLDivElement>
  onMouseDown?: (e: MouseEvent) => void
}) {
  return (
    <div ref={ref} className="pill-row" onMouseDown={onMouseDown} role="status" aria-label={`NexusVoice: ${props.state}`}>
      {look === 'island' ? <Island {...props} /> : <Body look={look} {...props} />}
    </div>
  )
}

const pillClass = (state: PillState) => `pill pill--${state}`

const ORB = SHAPE_BOX.orb.w
const DISPLAY = { ...SHAPE_BOX.display, radius: 8 }
/** A working display folds into a square, as the round shapes stay round. */
const DISPLAY_WORKING = { w: 36, h: 36, radius: 8 }

/** Orb and Display: the whole surface is the voice. Each floats its words in
 *  a bubble and puts dictation controls on satellites either side. */
function Body({ look, pill, state, live, levelsRef, preview = false, onTogglePause, onCommit }: ShapeProps & { look: 'orb' | 'display' }) {
  const theme = pillThemeDef(pill.theme)
  const mode = modeOf(state)
  const dictating = isDictation(state)
  const paused = state === 'dictation-paused'
  const orb = look === 'orb'
  // Iris rings the mic, and chases a light round while processing.
  const iris = orb && pill.orbVoice === 'iris'
  const working = mode === 'processing'
  const size = orb ? { w: ORB, h: ORB, radius: ORB / 2 } : working ? DISPLAY_WORKING : DISPLAY

  return (
    <>
      {live && <Bubble theme={pill.theme} size={pill.transcriptSize} paused={paused} />}
      {dictating && <Satellite theme={pill.theme}><PauseControl paused={paused} onClick={onTogglePause} /></Satellite>}
      <div
        className={pillClass(state)}
        data-pill-theme={pill.theme}
        data-pill-look={look}
        style={{ width: size.w, height: size.h, borderRadius: size.radius }}
      >
        {(orb || !working) && (
          <BodyCanvas
            voice={orb ? pill.orbVoice : pill.displayVoice}
            width={size.w}
            height={size.h}
            mode={mode}
            levelsRef={levelsRef}
            accent={theme.accentRgb}
            preview={preview}
          />
        )}
        {orb && (mode === 'idle' || iris) && <MicIcon />}
        {working && !iris && <Spinner state={state} accentRgb={theme.accentRgb} square={!orb} />}
      </div>
      {dictating && <Satellite theme={pill.theme}><CommitControl onClick={onCommit} /></Satellite>}
    </>
  )
}

/** A control on its own small round surface, beside a shape too small to hold it. */
function Satellite({ theme, children }: { theme: PillSettings['theme']; children: ReactNode }) {
  return <div className="pill pill-sat" data-pill-theme={theme}>{children}</div>
}

/** The capsule's size, except that it stretches wide to listen. */
const ISLAND_WIDTH: Record<PillState, number> = {
  idle: CAPSULE_WIDTH.idle,
  error: CAPSULE_WIDTH.error,
  recording: SHAPE_BOX.island.w,
  dictation: SHAPE_BOX.island.w,
  'dictation-paused': SHAPE_BOX.island.w,
  processing: CAPSULE_WIDTH.processing,
  downloading: CAPSULE_WIDTH.downloading,
}
const ISLAND_H = SHAPE_BOX.island.h
/** What's left for the waveform beside the icon or controls and the timer. */
const LANE_W = { recording: 190, dictation: 168 }
/** Enough words to overflow the ticker; older ones are masked off anyway. */
const TICKER_WORDS = 14

/** A wide bar with a timer and a long waveform. With the live transcript on,
 *  the words take the waveform's place, so it never needs a bubble. */
function Island({ pill, state, live, levelsRef, preview = false, onTogglePause, onCommit }: ShapeProps) {
  const theme = pillThemeDef(pill.theme)
  const mode = modeOf(state)
  const dictating = isDictation(state)
  const listening = state === 'recording' || dictating
  const seconds = useElapsed(listening)

  return (
    <div
      className={pillClass(state)}
      data-pill-theme={pill.theme}
      data-pill-look="island"
      style={{ width: ISLAND_WIDTH[state], height: ISLAND_H, borderRadius: ISLAND_H / 2 }}
    >
      {mode === 'processing' && <Spinner state={state} accentRgb={theme.accentRgb} />}
      {(state === 'idle' || state === 'error') && (
        <>
          <MicIcon />
          {state === 'idle' ? <span className="pill__brand">NexusVoice</span> : <span className="pill__error-label">Error</span>}
        </>
      )}
      {listening && (
        <>
          {dictating ? <PauseControl paused={state === 'dictation-paused'} onClick={onTogglePause} /> : <MicIcon />}
          <span className="pill__timer">{fmtClock(seconds)}</span>
          {live
            ? <div className="pill__ticker"><span><LiveText tail={TICKER_WORDS} /></span></div>
            : (
              <BodyCanvas
                className="pill__lane"
                voice={pill.islandVoice}
                width={dictating ? LANE_W.dictation : LANE_W.recording}
                height={20}
                mode={mode}
                levelsRef={levelsRef}
                accent={theme.accentRgb}
                preview={preview}
              />
            )}
          {dictating && <CommitControl onClick={onCommit} />}
        </>
      )}
    </div>
  )
}

/** Whole seconds since `on` turned true; 0 while off. */
function useElapsed(on: boolean) {
  const [seconds, setSeconds] = useState(0)
  useEffect(() => {
    if (!on) return
    const start = performance.now()
    const id = setInterval(() => setSeconds(Math.floor((performance.now() - start) / 1000)), 250)
    return () => {
      clearInterval(id)
      setSeconds(0)
    }
  }, [on])
  return seconds
}
