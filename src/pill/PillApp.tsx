import { useEffect, useState, useCallback, useRef, type MouseEvent as ReactMouseEvent } from 'react'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { commands } from '../shared/bindings'
import { extractErrorMessage } from '../shared/errors'
import { useEventListener, useFlash } from '../shared/hooks'
import { useSlice } from '../shared/mirror'
import { useDownloadSummary } from '../features/models/queries'
import { usePillSettings } from '../features/settings/queries'
import { BARS } from '../shared/waveform'
import { resetPartial, setPartial, useHasPartial } from './livePartial'
import { Capsule } from './Capsule'
import { CAPSULE_WIDTH, isDictation as isDictationState, type PillState } from './looks'
import { Bubble } from './parts'
import { Shape } from './shapes'
import { setHitbox } from './hitbox'
import { NoticeBox } from './NoticeBox'
import { useFadingNotice, useWaitNotice, type Notice } from './notices'
import { usePillGeometry } from './usePillGeometry'
import { usePillVisibility } from './usePillVisibility'
import './PillApp.css'
import './pill.css'

/** A hidden or returning pill is a circle, the shape it blooms from. */
const BLOOM_WIDTH = 32
/** Long enough to read two lines. */
const NOTICE_MS = 5000

type SessionState = Exclude<PillState, 'downloading'>

export function PillApp() {
  const status = useSlice('recording', recording => recording.status)
  const [errorShown, flashError, clearError] = useFlash(false, NOTICE_MS)
  // Any state but idle replaces the error, which doesn't come back after it.
  const [seenStatus, setSeenStatus] = useState(status)
  if (status !== seenStatus) {
    setSeenStatus(status)
    if (status !== 'idle') clearError()
  }
  const session: SessionState = errorShown ? 'error' : status
  const [errorMsg, setErrorMsg] = useState('')
  // From Rust's download registry, shared with the Models page. Null when idle.
  const downloadPct = useDownloadSummary()
  // Downloads show only when nothing else needs the pill.
  const state: PillState = session === 'idle' && downloadPct !== null ? 'downloading' : session
  const [flashed, flashNotice] = useFlash<Notice | null>(null, NOTICE_MS)
  const warn = useCallback((text: string) => flashNotice({ tone: 'warn', text }), [flashNotice])
  const waiting = useWaitNotice()
  const onCpu = useSlice('engine', engine => engine.onCpu)
  useEffect(() => {
    if (onCpu) warn('The graphics card failed. Using the processor now, which is slower.')
  }, [onCpu, warn])
  const pill = usePillSettings()
  const { theme: pillTheme, look, liveTranscript, transcriptPlacement, transcriptSize, whenIdle } = pill
  const capsule = look === 'capsule'
  const hasPartial = useHasPartial()
  // Canvas styles read levels off a ref so a 30 Hz stream never re-renders.
  const levelsRef = useRef<number[]>(new Array(BARS).fill(0))
  const textRef = useRef<HTMLDivElement | null>(null)
  const innerRef = useRef<HTMLSpanElement | null>(null)
  const pillRef = useRef<HTMLDivElement | null>(null)
  const shapeRef = useRef<HTMLDivElement | null>(null)
  const hostRef = useRef<HTMLDivElement | null>(null)

  const notice: Notice | null = state === 'error' ? { tone: 'error', text: errorMsg }
    : flashed ?? waiting
    // The other shapes have no room for a download's progress.
    ?? (state === 'downloading' && !capsule ? { tone: 'wait', text: `Downloading ${downloadPct}%` } : null)
  const { shown: shownNotice, leaving } = useFadingNotice(notice)

  const visibility = usePillVisibility(state !== 'idle' || notice !== null, whenIdle)
  // Room for the state's contents: not while hidden or still a circle.
  const settled = visibility === 'shown' || visibility === 'opening'

  const isRecording = state === 'recording'
  const isDictation = isDictationState(state)
  const isPaused = state === 'dictation-paused'

  const showWords = liveTranscript && (isRecording || isDictation) && hasPartial
  const wantsCard = capsule && transcriptPlacement === 'card' && showWords
  // The island shows them in itself.
  const wantsBubble = showWords && (capsule ? transcriptPlacement === 'bubble' : look !== 'island')
  const frame = usePillGeometry(wantsCard, settled ? CAPSULE_WIDTH[state] : BLOOM_WIDTH, pillRef, innerRef, textRef)

  const handleDragStart = useCallback((e: ReactMouseEvent) => {
    if ((e.target as HTMLElement).closest('button')) return
    e.preventDefault()
    // startDragging must fire synchronously on the mousedown tick — awaiting
    // it breaks drag on Windows.
    void getCurrentWindow().startDragging()
  }, [])

  // Waveform levels come from the capture thread, 8 bands of 0–1. The backend
  // sends a zeroed frame on stop, so the bars settle flat on their own. A NaN
  // band arrives as null and reads as silence.
  useEventListener('pillWaveform', (levels) => {
    levelsRef.current = levels.map((lvl) => Math.min(Math.max(lvl ?? 0, 0), 1))
  })

  useEffect(() => {
    void getCurrentWindow().setAlwaysOnTop(true)
  }, [])

  // A resize never reports the bloom's transform, so its end does.
  const hidden = visibility === 'hidden'
  useEffect(() => {
    const target = capsule ? pillRef.current : shapeRef.current
    const host = hostRef.current
    if (!target || !host) return
    const report = () => setHitbox(hidden ? null : target)
    report()
    const observer = new ResizeObserver(report)
    observer.observe(target)
    // The host's own transition, not one bubbling up from inside the pill.
    const bloomed = (e: TransitionEvent) => { if (e.target === host) report() }
    window.addEventListener('resize', report)
    host.addEventListener('transitionend', bloomed)
    return () => {
      observer.disconnect()
      window.removeEventListener('resize', report)
      host.removeEventListener('transitionend', bloomed)
    }
  }, [hidden, capsule])

  const showError = useCallback((msg: string) => {
    setErrorMsg(msg)
    flashError(true)
  }, [flashError])

  useEventListener('transcriptionPartial', (p) => {
    if (p.committed || p.tentative) setPartial(p)
  })
  useEventListener('transcriptionPartialEnd', () => setPartial(null))
  useEffect(() => resetPartial, [])

  useEffect(() => {
    if (status !== 'recording' && status !== 'dictation' && status !== 'dictation-paused') setPartial(null)
  }, [status])
  // Rust sends nothing while the preview is off, so what was shown is stale;
  // it resends the current text once the preview is back on.
  useEffect(() => { if (!liveTranscript) setPartial(null) }, [liveTranscript])

  useEventListener('transcriptionComplete', ({ pasteError, saved }) => {
    if (pasteError) warn(saved ? "Couldn't paste - it's saved in your history" : "Couldn't paste or save this dictation")
  })
  useEventListener('transcriptionError', showError)
  useEventListener('transcriptionWarning', warn)
  useEventListener('wordsLearned', words => flashNotice({ tone: 'good', text: `Learned ${words.join(', ')}` }))

  const handleCommitDictation = useCallback(async () => {
    try {
      await commands.commitDictation()
    } catch (err: unknown) {
      warn(extractErrorMessage(err, 'Could not finish dictation'))
    }
  }, [warn])

  const handleToggleDictationPause = useCallback(async () => {
    try {
      if (state === 'dictation') await commands.pauseDictation()
      else if (state === 'dictation-paused') await commands.resumeDictation()
    } catch (err: unknown) {
      warn(extractErrorMessage(err, 'Could not change dictation'))
    }
  }, [state, warn])

  return (
    <div ref={hostRef} className="pill-host" data-visibility={visibility}>
      <div className={`pill-above${frame.roomy ? ' pill-above--inset' : ''}`}>
        <div aria-live={notice?.tone === 'error' ? 'assertive' : 'polite'}>
          {shownNotice && <NoticeBox notice={shownNotice} leaving={leaving} />}
        </div>
        {wantsBubble && <Bubble theme={pillTheme} size={transcriptSize} paused={isPaused} />}
      </div>

      {capsule ? (
        <Capsule
          ref={pillRef}
          textRef={textRef}
          innerRef={innerRef}
          onMouseDown={handleDragStart}
          pill={pill}
          state={state}
          levelsRef={levelsRef}
          frame={frame}
          settled={settled}
          downloadPct={downloadPct}
          errorMsg={errorMsg}
          onTogglePause={handleToggleDictationPause}
          onCommit={handleCommitDictation}
        />
      ) : (
        <Shape
          look={look}
          ref={shapeRef}
          onMouseDown={handleDragStart}
          pill={pill}
          state={state}
          live={showWords}
          levelsRef={levelsRef}
          onTogglePause={handleToggleDictationPause}
          onCommit={handleCommitDictation}
        />
      )}
    </div>
  )
}
