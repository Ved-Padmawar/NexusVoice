import { Outlet, Link, useLocation } from 'react-router'
import { useEffect } from 'react'
import { BookOpenIcon, DownloadSimpleIcon, SquaresFourIcon, ArrowClockwiseIcon, GearIcon, UsersThreeIcon } from '@phosphor-icons/react'
import { toast } from 'sonner'
import { useAppStore } from './store/useAppStore'
import { ROUTES } from './routes'
import { useSlice } from './mirror'
import { preloadRoute } from './routeModules'
import { commands } from '../shared/bindings'
import { extractErrorMessage } from '../shared/errors'
import { cn } from '../shared/utils'
import { DevBadge } from '../shared/ui/DevBadge'
import { TitleBar } from '../shared/ui/TitleBar'
import { navItem } from '../shared/ui/navItem'
import logoUrl from '../assets/logo.png'

const PHASE = 'col-start-1 row-start-1 transition-[opacity,filter,visibility] duration-300'
const phase = (shown: boolean) => (shown ? 'visible opacity-100 blur-0' : 'invisible opacity-0 blur-[3px]')

/** The whole update flow in one card: Install, then it fills as it downloads,
 *  then Restart. The phases share one grid cell, so the card keeps its size. */
function UpdateCard() {
  const status = useAppStore(s => s.updateStatus)
  const version = useAppStore(s => s.updateVersion)
  const progress = useAppStore(s => s.updateProgress)
  const downloadUpdate = useAppStore(s => s.downloadUpdate)
  const restartForUpdate = useAppStore(s => s.restartForUpdate)

  if (status !== 'available' && status !== 'downloading' && status !== 'ready') return null

  return (
    <div className="grid px-2 pb-2">
      <button
        type="button"
        onClick={downloadUpdate}
        tabIndex={status === 'available' ? 0 : -1}
        className={cn(PHASE, phase(status === 'available'), 'inline-flex h-8 cursor-pointer items-center justify-center gap-1.5 rounded-lg bg-accent-soft px-3.5 text-xs font-semibold text-accent-ink ring-1 ring-accent-line ring-inset hover:bg-accent/25 hover:ring-accent')}
      >
        <DownloadSimpleIcon size={13} weight="bold" />Install v{version}
      </button>
      <span
        role="progressbar"
        aria-valuenow={progress}
        aria-label="Downloading update"
        className={cn(PHASE, phase(status === 'downloading'), 'relative inline-flex h-8 items-center justify-center overflow-hidden rounded-lg bg-accent-soft px-3.5 text-xs font-semibold text-accent-ink tabular-nums ring-1 ring-accent-line ring-inset')}
      >
        <span className="absolute inset-y-0 left-0 bg-accent/30 transition-[width] duration-300 ease-linear" style={{ width: `${progress}%` }} />
        <span className="relative">Downloading {progress}%</span>
      </span>
      <button
        type="button"
        onClick={restartForUpdate}
        tabIndex={status === 'ready' ? 0 : -1}
        className={cn(PHASE, phase(status === 'ready'), 'inline-flex h-8 cursor-pointer items-center justify-center gap-1.5 rounded-lg bg-success-soft px-3.5 text-xs font-semibold text-success ring-1 ring-success/30 ring-inset hover:bg-success/25 hover:ring-success/60')}
      >
        <ArrowClockwiseIcon size={13} weight="bold" />Restart to update
      </button>
    </div>
  )
}

const NAV = [
  { path: ROUTES.DASHBOARD,  label: 'Dashboard',  Icon: SquaresFourIcon },
  { path: ROUTES.DICTIONARY, label: 'Dictionary', Icon: BookOpenIcon },
  { path: ROUTES.SETTINGS,   label: 'Settings',   Icon: GearIcon },
]

export function Layout() {
  const setActiveRoute = useAppStore((s) => s.setActiveRoute)
  const hasHotkey = useSlice('settings', settings => settings.hotkeys.pushToTalk !== null)
  const location = useLocation()

  useEffect(() => {
    setActiveRoute(location.pathname)
  }, [location.pathname, setActiveRoute])

  return (
    <div className="app-shell grid h-dvh grid-cols-[200px_minmax(0,1fr)] overflow-hidden bg-bg text-base">
      <aside className="relative z-10 flex h-full min-h-0 flex-col border-r border-line bg-sidebar">
        <div className="flex items-center px-3.5 pt-7 pb-3.5" data-tauri-drag-region>
          <Link to={ROUTES.DASHBOARD} className="no-drag flex items-center gap-2.25">
            <img src={logoUrl} alt="NexusVoice" className="size-9 shrink-0 rounded-md" />
            <div>
              <div className="flex items-center gap-1.5">
                <div className="text-[13px] leading-none font-black tracking-[-0.02em]">
                  <span className="text-fg">Nexus</span><span className="text-accent-ink">Voice</span>
                </div>
                <DevBadge />
              </div>
              <div className="mt-0.5 text-2xs tracking-[0.03em] text-fg-2">v{__APP_VERSION__}</div>
            </div>
          </Link>
        </div>

        <nav className="flex flex-1 flex-col gap-px overflow-y-auto p-2" aria-label="Main">
          {NAV.map(({ path, label, Icon }) => {
            const active = location.pathname === path
            return (
              <Link
                key={path}
                to={path}
                aria-current={active ? 'page' : undefined}
                onPointerEnter={() => preloadRoute(path)}
                onFocus={() => preloadRoute(path)}
                className={navItem(active)}
              >
                <Icon size={15} className="shrink-0" />
                {label}
                {path === ROUTES.SETTINGS && !hasHotkey && (
                  <span className="ml-auto size-1.5 rounded-full bg-warning" aria-label="No hotkey set" />
                )}
              </Link>
            )
          })}
          <button
            type="button"
            onClick={() => { commands.openMeetingsWindow().catch((e: unknown) => toast.error(extractErrorMessage(e, 'Could not open Meetings'))) }}
            className={cn(navItem(false), 'w-full cursor-pointer')}
          >
            <UsersThreeIcon size={15} className="shrink-0" />
            Meetings
          </button>
        </nav>

        <UpdateCard />
      </aside>

      <div className="relative grid min-h-0 min-w-0 grid-rows-[32px_minmax(0,1fr)]">
        <TitleBar />
        {/* Keyed by route, so each page plays its entrance once. */}
        <main key={location.pathname} className="grid min-h-0 min-w-0 animate-[page-in_260ms_var(--ease-out-quint)]">
          <Outlet />
        </main>
      </div>
    </div>
  )
}
