import { memo, useLayoutEffect, useRef } from 'react'
import { CheckIcon, PauseIcon, PlayIcon } from '@phosphor-icons/react'
import { useSlice } from '../shared/mirror'
import type { PillTheme, TranscriptSize } from '../shared/types'
import { usePartial } from './livePartial'
import type { PillState } from './looks'

export function MicIcon() {
  return (
    <div className="pill__icon">
      <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round">
        <path d="M12 2a3 3 0 0 1 3 3v7a3 3 0 0 1-6 0V5a3 3 0 0 1 3-3z" />
        <path d="M19 10a7 7 0 0 1-14 0" />
        <line x1="12" y1="19" x2="12" y2="22" />
        <line x1="9" y1="22" x2="15" y2="22" />
      </svg>
    </div>
  )
}

export function Brand() {
  const loading = useSlice('engine', ({ state }) => state === 'loading' || state === 'restarting')
  return <span className="pill__brand">{loading ? 'Loading…' : 'NexusVoice'}</span>
}

/** The words heard so far: committed, then the tentative tail. `tail` keeps
 *  only the newest committed words, for a one-line ticker. */
export const LiveText = memo(function LiveText({ tail }: { tail?: number }) {
  const partial = usePartial()
  const committed = tail && partial ? partial.committed.split(' ').slice(-tail).join(' ') : partial?.committed
  return (
    <>
      <span className="pill__committed">{committed}</span>
      {partial?.tentative && <> <span className="pill__tentative">{partial.tentative}</span></>}
    </>
  )
})

const DOWNLOAD_RGB = '245,158,11'

/** A download spins amber, anything else in the theme's accent. `square`
 *  runs a light round a square's edge instead, for the square shapes. */
export function Spinner({ state, accentRgb, square = false }: { state: PillState; accentRgb: string; square?: boolean }) {
  const rgb = state === 'downloading' ? DOWNLOAD_RGB : accentRgb
  return (
    <div className="pill__spinner-slot">
      {square
        ? (
          <svg className="pill__square-spinner" viewBox="0 0 22 22" fill="none" strokeWidth="1.5">
            <rect x="0.75" y="0.75" width="20.5" height="20.5" rx="5" pathLength="100" stroke={`rgba(${rgb},0.15)`} />
            <rect x="0.75" y="0.75" width="20.5" height="20.5" rx="5" pathLength="100" stroke={`rgba(${rgb},0.9)`} strokeDasharray="25 75" strokeLinecap="round" />
          </svg>
        )
        : (
          <div
            className="pill__spinner"
            style={{ borderRadius: '50%', border: `1.5px solid rgba(${rgb},0.15)`, borderTopColor: `rgba(${rgb},0.9)` }}
          />
        )}
    </div>
  )
}

export function PauseControl({ paused, onClick }: { paused: boolean; onClick?: () => void }) {
  return (
    <button
      type="button"
      className="pill__control"
      onClick={onClick}
      aria-label={paused ? 'Resume dictation' : 'Pause dictation'}
      title={paused ? 'Resume' : 'Pause'}
    >
      {paused ? <PlayIcon size={11} weight="bold" /> : <PauseIcon size={11} weight="bold" />}
    </button>
  )
}

export function CommitControl({ onClick }: { onClick?: () => void }) {
  return (
    <button type="button" className="pill__control pill__control--commit" onClick={onClick} aria-label="Commit dictation" title="Save">
      <CheckIcon size={12} weight="bold" />
    </button>
  )
}

/** The live transcript floating above the pill on its own surface, newest
 *  words kept in view and older lines fading out under the top edge. */
export function Bubble({ theme, size, paused }: { theme: PillTheme; size: TranscriptSize; paused: boolean }) {
  const textRef = useRef<HTMLDivElement>(null)
  const innerRef = useRef<HTMLSpanElement>(null)

  useLayoutEffect(() => {
    const text = textRef.current
    const inner = innerRef.current
    if (!text || !inner) return
    const follow = () => { text.scrollTop = text.scrollHeight }
    follow()
    const observer = new ResizeObserver(follow)
    observer.observe(inner)
    // A message above the bubble can shrink it.
    observer.observe(text)
    return () => observer.disconnect()
  }, [])

  return (
    <div className="pill pill-bubble" data-pill-theme={theme} data-text-size={size}>
      <div ref={textRef} className="pill__transcript">
        <span ref={innerRef} style={{ display: 'block' }}>
          <LiveText />
          {!paused && <span className="pill__caret" />}
        </span>
      </div>
    </div>
  )
}
