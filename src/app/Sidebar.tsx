import { memo, useEffect, useMemo, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from 'react'
import { Link, useNavigate } from 'react-router'
import { getName } from '@tauri-apps/api/app'
import logoUrl from '../assets/logo.png'
import { useModelInUseName } from '../features/models/queries'
import { useComputerName, useOnServer } from '../features/server/queries'
import { useInjectionStatus, usePillSetting } from '../features/settings/queries'
import { PILL_LOOKS } from '../pill/looks'
import { useSlice } from '../shared/mirror'
import { keyLabel } from '../shared/platform'
import { SearchInput } from '../shared/ui/SearchInput'
import { capitalize, cn } from '../shared/utils'
import { MAIN_PAGES, PAGES, pageTint, SETTINGS_PAGE_IDS, type PageId, type SettingsPageId } from './pages'
import { preloadRoute } from './routeModules'
import { findSettings, type Found } from './settingsSearch'
import { useAppStore } from './store/useAppStore'
import { UpdateCard } from './UpdateCard'
import type { OpenedSetting } from './useOpenSettings'

const MAIN_PAGE_IDS = Object.keys(MAIN_PAGES) as (keyof typeof MAIN_PAGES)[]

/** The recording keys, or why they do nothing. */
function recordingSummary(canType: boolean, keys: string | null, granted: string | null) {
  if (!canType) return { text: 'Can’t type', missing: true }
  if (!keys) return { text: 'Not set', missing: true }
  if (granted !== keys) return { text: 'Keys taken', missing: true }
  return { text: keys.split('+').map(keyLabel).join(' ') }
}

/** What each settings page is set to; `missing` when nothing works without it. */
function useSummaries(): Partial<Record<SettingsPageId, { text: string; missing?: boolean }>> {
  const hotkey = useSlice('settings', settings => settings.hotkeys.pushToTalk)
  const granted = useSlice('hotkeys', hotkeys => hotkeys.pushToTalk)
  const model = useModelInUseName()
  const onServer = useOnServer()
  const computer = useComputerName()
  const [look] = usePillSetting('look')
  const theme = useAppStore(s => s.theme)
  const canType = useInjectionStatus({ look: false }).data?.selected !== null

  return {
    recording: recordingSummary(canType, hotkey, granted),
    models: onServer ? { text: computer } : model ? { text: model.split(' ')[0] } : { text: 'None', missing: true },
    pill: { text: PILL_LOOKS.find(l => l.value === look)!.label },
    themes: { text: capitalize(theme) },
  }
}

const ROW = 'relative flex w-full shrink-0 items-center gap-2.5 rounded-md px-2.5 text-base transition-colors duration-120'

/** Memoized, like the found rows, so typing renders only the rows that change. */
const PageLink = memo(function PageLink({ id, active, summary, missing }: { id: PageId; active: boolean; summary?: string; missing?: boolean }) {
  const { path, label, Icon } = PAGES[id]
  return (
    <Link
      to={path}
      aria-current={active ? 'page' : undefined}
      onPointerEnter={() => preloadRoute(path)}
      onFocus={() => preloadRoute(path)}
      style={pageTint(id)}
      className={cn(
        ROW,
        "h-8 before:absolute before:top-1/2 before:left-0 before:h-4 before:w-0.75 before:-translate-y-1/2 before:rounded-r-[3px] before:bg-accent before:transition-[scale] before:duration-200 before:ease-out-quint before:content-['']",
        active ? 'bg-surface font-semibold text-fg before:scale-y-100' : 'font-medium text-fg-2 before:scale-y-0 hover:bg-surface hover:text-fg',
      )}
    >
      <Icon size={16} weight="bold" className="shrink-0 text-(--page)" />
      <span className="shrink-0">{label}</span>
      {summary && <span className={cn('ml-auto min-w-0 truncate text-xs font-normal', missing ? 'text-warning' : 'text-muted')}>{summary}</span>}
    </Link>
  )
})

const FoundLink = memo(function FoundLink({ found, index, picked, onPick }: { found: Found; index: number; picked: boolean; onPick: (index: number) => void }) {
  const { title, page, where, setting } = found
  const { path, Icon } = PAGES[page]
  return (
    <Link
      id={`found-${index}`}
      to={path}
      state={{ setting } satisfies OpenedSetting}
      onPointerEnter={() => preloadRoute(path)}
      onClick={() => onPick(index)}
      style={pageTint(page)}
      className={cn(ROW, 'h-11 font-medium', picked ? 'bg-accent-soft text-fg' : 'text-fg-2 hover:bg-surface hover:text-fg')}
    >
      <Icon size={16} weight="bold" className="shrink-0 text-(--page)" />
      <span className="min-w-0 flex-1">
        <span className="block truncate leading-4.5">{title}</span>
        <span className="block text-xs font-normal text-fg-2">{where}</span>
      </span>
    </Link>
  )
})

/** The whole app in one list. Each settings page shows what it is set to, and
 *  typing turns the list into the pages and settings that match. */
export function Sidebar({ pathname }: { pathname: string }) {
  const summaries = useSummaries()
  const navigate = useNavigate()
  const [query, setQuery] = useState('')
  const [picked, setPicked] = useState(0)
  const searchRef = useRef<HTMLInputElement>(null)
  const listRef = useRef<HTMLElement>(null)
  const found = useMemo(() => findSettings(query), [query])

  const [isDev, setIsDev] = useState(false)
  useEffect(() => {
    getName()
      .then(name => setIsDev(name.toLowerCase().endsWith('dev')))
      .catch(() => setIsDev(false))
  }, [])

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!e.ctrlKey || e.key.toLowerCase() !== 'f') return
      e.preventDefault()
      searchRef.current?.select()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])

  const search = (text: string) => {
    setQuery(text)
    setPicked(0)
    listRef.current!.scrollTop = 0
  }

  const onSearchKey = (e: ReactKeyboardEvent) => {
    if (e.key === 'Escape') search('')
    if (found.length === 0) return
    if (e.key === 'Enter') {
      const { page, setting } = found[picked]
      void navigate(PAGES[page].path, { state: { setting } satisfies OpenedSetting })
    } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault()
      const next = (picked + (e.key === 'ArrowDown' ? 1 : -1) + found.length) % found.length
      setPicked(next)
      listRef.current!.children[next].scrollIntoView({ block: 'nearest' })
    }
  }

  return (
    <aside className="relative z-10 flex h-full min-h-0 flex-col border-r border-line bg-sidebar">
      <div className="flex items-center px-3.5 pt-5 pb-3.5" data-tauri-drag-region>
        <Link to={MAIN_PAGES.dashboard.path} className="group no-drag flex items-center gap-2.25">
          <img src={logoUrl} alt="NexusVoice" className="size-8 shrink-0 rounded-md" />
          <span>
            <span className="flex items-center gap-1.5 text-base leading-none font-black tracking-[-0.02em]">
              <span><span className="text-fg">Nexus</span><span className="text-accent-ink">Voice</span></span>
              {isDev && <span className="rounded-xs bg-accent-soft px-1.25 py-px text-[9px] leading-none font-bold tracking-[0.06em] text-accent-ink uppercase">Dev</span>}
            </span>
            <span className="mt-1 block text-xs leading-none text-muted transition-colors group-hover:text-fg">v{__APP_VERSION__}</span>
          </span>
        </Link>
      </div>

      <div className="px-2.5 pb-2">
        <SearchInput
          ref={searchRef}
          aria-label="Find a setting"
          placeholder="Find a setting"
          value={query}
          aria-activedescendant={found.length > 0 ? `found-${picked}` : undefined}
          onChange={search}
          onKeyDown={onSearchKey}
          hint={<kbd className="rounded-xs px-1 text-xs text-muted ring-1 ring-line-soft ring-inset">Ctrl F</kbd>}
          className="ring-line-soft"
        />
      </div>

      <nav ref={listRef} aria-label="Main" className="flex min-h-0 flex-1 flex-col gap-px overflow-y-auto px-2.5 pb-2">
        {query.trim() ? (
          <>
            {found.map((f, i) => <FoundLink key={`${f.where} ${f.title}`} found={f} index={i} picked={i === picked} onPick={setPicked} />)}
            {found.length === 0 && <p className="px-2.5 py-2 text-sm text-muted">Nothing matches “{query.trim()}”.</p>}
          </>
        ) : (
          <>
            {MAIN_PAGE_IDS.map(id => <PageLink key={id} id={id} active={pathname === PAGES[id].path} />)}
            <h2 className="mt-4 mb-1 px-2.5 text-xs font-semibold text-muted">Settings</h2>
            {SETTINGS_PAGE_IDS.map(id => <PageLink key={id} id={id} active={pathname === PAGES[id].path} summary={summaries[id]?.text} missing={summaries[id]?.missing} />)}
          </>
        )}
      </nav>

      <UpdateCard />
    </aside>
  )
}
