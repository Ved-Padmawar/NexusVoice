import { useEffect, useRef, type ComponentType } from 'react'
import { Navigate, useLocation, useParams } from 'react-router'
import { ErrorBoundary } from '../../app/ErrorBoundary'
import { PageTitle } from '../../app/PageTitle'
import { SETTINGS_PAGES, type SettingsPageId } from '../../app/pages'
import type { OpenedSetting } from '../../app/useOpenSettings'
import { AboutPage } from './AboutPage'
import { ManageDownloads, ModelsPage } from './ModelsPage'
import { PillPage } from './PillPage'
import { RecordingPage } from './RecordingPage'
import { ThemesPage } from './ThemesPage'

/** `Action` sits at the right of the page's title. */
const CONTENT: Record<SettingsPageId, { Content: ComponentType; Action?: ComponentType }> = {
  recording: { Content: RecordingPage },
  models: { Content: ModelsPage, Action: ManageDownloads },
  pill: { Content: PillPage },
  themes: { Content: ThemesPage },
  about: { Content: AboutPage },
}

const ROW_FOUND = { background: 'var(--accent-soft)', boxShadow: 'inset 0 0 0 1px var(--accent-line)' }
/** A section has no edge of its own, so its light stands a little off it. */
const SECTION_FOUND = { background: 'var(--accent-soft)', boxShadow: '0 0 0 8px var(--accent-soft)', outline: '1px solid var(--accent-line)', outlineOffset: '8px' }

/** Its own corners, or those of the card it sits in where the two meet. */
function cornersOf(row: HTMLElement) {
  const radiusOf = (el: Element) => getComputedStyle(el).borderTopLeftRadius
  let card: Element = row
  while (radiusOf(card) === '0px' && card.parentElement) card = card.parentElement
  const [a, b] = [row.getBoundingClientRect(), card.getBoundingClientRect()]
  const meets = (...sides: ('top' | 'right' | 'bottom' | 'left')[]) => sides.every(side => Math.abs(a[side] - b[side]) < 1)
  return ([['top', 'left'], ['top', 'right'], ['bottom', 'right'], ['bottom', 'left']] as const)
    .map(corner => (meets(...corner) ? radiusOf(card) : '0px')).join(' ')
}

/** Scrolls to the setting the page was opened for and lights it up for a moment. */
function useOpenedSetting() {
  const ref = useRef<HTMLDivElement>(null)
  const { key, state } = useLocation()
  useEffect(() => {
    const setting = (state as OpenedSetting)?.setting
    if (!setting) return
    // The last match: a section can share its name with a row inside it.
    const row = [...ref.current!.querySelectorAll<HTMLElement>('[data-setting]')].reverse().find(el => el.dataset.setting === setting)
    if (!row) return
    row.scrollIntoView({ block: 'nearest' })
    const section = row.tagName === 'SECTION'
    const found = section ? SECTION_FOUND : ROW_FOUND
    const borderRadius = section ? '8px' : cornersOf(row)
    const light = row.animate([{ ...found, borderRadius, offset: 0 }, { ...found, borderRadius, offset: 0.55 }, { borderRadius }], { duration: 1600, easing: 'ease-out' })
    return () => light.cancel()
  }, [key, state])
  return ref
}

const isPage = (page: string | undefined): page is SettingsPageId => page !== undefined && Object.hasOwn(CONTENT, page)

export function Settings() {
  const { page } = useParams()
  return isPage(page) ? <SettingsPage key={page} id={page} /> : <Navigate to={SETTINGS_PAGES.recording.path} replace />
}

/** The title stays put while the settings under it scroll, and when they break. */
function SettingsPage({ id }: { id: SettingsPageId }) {
  const { Content, Action } = CONTENT[id]
  const scrollRef = useOpenedSetting()
  return (
    <div className="flex min-h-0 min-w-0 flex-col">
      <header className="shrink-0 overflow-hidden px-7 pt-1.5 pb-1 scrollbar-gutter-stable">
        <PageTitle id={id} action={Action && <Action />} />
      </header>
      <div className="relative min-h-0 flex-1">
        <div aria-hidden="true" className="pointer-events-none absolute inset-x-0 top-0 z-10 h-4 bg-linear-to-b from-bg to-transparent" />
        <div ref={scrollRef} className="settings-scroll h-full scroll-py-4 overflow-y-auto overscroll-none px-7 scrollbar-gutter-stable">
          <ErrorBoundary>
            <div className="@container flex flex-col gap-6 pt-4 pb-1 transition-opacity duration-160 starting:opacity-0">
              <Content />
            </div>
          </ErrorBoundary>
          <div aria-hidden="true" className="settings-end" />
        </div>
      </div>
    </div>
  )
}
