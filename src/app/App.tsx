import { useShallow } from 'zustand/react/shallow'
import { useEffect, useState, lazy, Suspense } from 'react'
import { BrowserRouter, Routes, Route, Navigate, useLocation } from 'react-router'
import { Toaster } from 'sonner'

import { useAppStore } from './store/useAppStore'
import { listenForJobsFinishing } from '../features/history/jobs'
import { listenForLanguageReset } from '../features/models/queries'
import { listenForCudaNotices, useCuda } from '../features/models/cuda'
import { MAIN_PAGES, SETTINGS_PAGES } from './pages'
import { useDelayedFlag } from '../shared/hooks'
import { KeepLoaded } from './KeepLoaded'
import { Layout } from './Layout'
import { ErrorBoundary } from './ErrorBoundary'
import { Dashboard } from '../features/history/Dashboard'
import { SettingsPage as Settings, DictionaryPage as Dictionary, preloadRoute } from './routeModules'
import { showMainWindow } from './showMainWindow'
import { setWindowVisible } from '../shared/frameClock'
import { setWindowShown } from '../shared/mirror'

/** Hidden to the tray, the window stops its animations and its History reads. */
function setShown(shown: boolean) {
  setWindowVisible(shown)
  setWindowShown(shown)
}

const Spinner = () => (
  <div className="size-7 animate-spin rounded-full border-2 border-line border-t-accent" />
)

/** Full-screen startup loader. Spinner appears only after a short delay so a fast
 * database open doesn't flash it; the themed background shows immediately. */
export function StartupLoader() {
  const showSpinner = useDelayedFlag(true, 250)
  return (
    <div className="flex min-h-dvh flex-col items-center justify-center gap-3.5 bg-bg" role="status" aria-live="polite" data-tauri-drag-region>
      {showSpinner && (
        <>
          <Spinner />
          <p className="text-sm text-muted">Loading…</p>
        </>
      )}
    </div>
  )
}

/** Suspense fallback for lazy routes — delayed so quick chunk loads don't flash. */
function RouteFallback() {
  const showSpinner = useDelayedFlag(true, 250)
  return (
    <div className="grid place-items-center" role="status">
      {showSpinner && <Spinner />}
    </div>
  )
}

// Each opens once or rarely, so neither loads at startup.
const CudaOfferModal = lazy(() => import('../features/models/CudaOfferModal').then(m => ({ default: m.CudaOfferModal })))
const ModelPickerModal = lazy(() => import('../features/models/ModelPickerModal').then(m => ({ default: m.ModelPickerModal })))

function App() {
  const { theme, starting, modelChosen, cudaOfferOpen, startup } = useAppStore(useShallow(s => ({
    theme: s.theme,
    starting: s.starting,
    modelChosen: s.modelChosen,
    cudaOfferOpen: s.cudaOfferOpen,
    startup: s.startup,
  })))
  const [initialRoute] = useState(() => useAppStore.getState().activeRoute)

  useEffect(() => {
    if (starting) return
    // Let the themed, populated page paint before revealing the native window.
    let frame = requestAnimationFrame(() => { frame = requestAnimationFrame(showMainWindow) })
    return () => cancelAnimationFrame(frame)
  }, [starting])

  useEffect(() => {
    if (starting) return
    const preload = () => { preloadRoute(SETTINGS_PAGES.recording.path); preloadRoute(MAIN_PAGES.dictionary.path) }
    if ('requestIdleCallback' in window) {
      const id = window.requestIdleCallback(preload, { timeout: 1000 })
      return () => window.cancelIdleCallback(id)
    }
    const id = setTimeout(preload, 200)
    return () => clearTimeout(id)
  }, [starting])

  useEffect(() => {
    startup()
  }, [startup])

  useEffect(() => {
    const cleanups = [listenForLanguageReset(), listenForCudaNotices(), listenForJobsFinishing()]
    return () => { cleanups.forEach(cleanup => cleanup.then(fn => fn()).catch(() => {})) }
  }, [])

  // Not tied to setup: new installs see it once the picker closes, upgrades on launch.
  const cudaKnown = useCuda() !== null
  useEffect(() => {
    if (!starting && modelChosen && cudaKnown) useAppStore.getState().offerCuda()
  }, [starting, modelChosen, cudaKnown])

  useEffect(() => {
    const t = setTimeout(() => {
      useAppStore.getState().checkForUpdate().catch(() => {})
    }, 3000)
    return () => clearTimeout(t)
  }, [])

  useEffect(() => {
    document.documentElement.dataset.theme = theme
  }, [theme])

  useEffect(() => {
    const onChange = () => setShown(!document.hidden)
    onChange()
    document.addEventListener('visibilitychange', onChange)
    return () => document.removeEventListener('visibilitychange', onChange)
  }, [])

  if (starting) {
    return <StartupLoader />
  }

  return (
    // As a transition, a page change waits behind the pill previews' animation: seconds on a slow PC.
    <BrowserRouter useTransitions={false}>
      <KeepLoaded />
      <AppRoutes initialRoute={initialRoute} />
      {/* No fallback: nothing should flash on screen while the chunk loads.
          The offer is optional, so if it breaks the app stays as it is. */}
      {cudaOfferOpen && (
        <ErrorBoundary fallback={() => null}>
          <Suspense fallback={null}>
            <CudaOfferModal />
          </Suspense>
        </ErrorBoundary>
      )}
      {!modelChosen && (
        <Suspense fallback={null}>
          <ModelPickerModal />
        </Suspense>
      )}
      <Toaster position="bottom-right" />
    </BrowserRouter>
  )
}

function AppRoutes({ initialRoute }: { initialRoute: string }) {
  const location = useLocation()
  return (
    <Routes location={location}>
      <Route path={MAIN_PAGES.dashboard.path} element={<Layout />}>
        <Route index element={
          <ErrorBoundary>
            <Dashboard />
          </ErrorBoundary>
        } />
        <Route path="settings/:page?" element={
          <ErrorBoundary>
            <Suspense fallback={<RouteFallback />}><Settings /></Suspense>
          </ErrorBoundary>
        } />
        <Route path={MAIN_PAGES.dictionary.path} element={
          <ErrorBoundary>
            <Suspense fallback={<RouteFallback />}><Dictionary /></Suspense>
          </ErrorBoundary>
        } />
        <Route path="*" element={<Navigate to={initialRoute} replace />} />
      </Route>
    </Routes>
  )
}

export default App
