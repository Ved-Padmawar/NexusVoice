import { attachConsole } from '@tauri-apps/plugin-log'
import '../index.css'
import App, { StartupLoader } from './App.tsx'
import { useAppStore } from './store/useAppStore'
import { showMainWindow } from './showMainWindow'
import { bootstrapMirror } from './mirrorBootstrap'
import { TitleBar } from './TitleBar'
import { ErrorScreen } from '../shared/ui/ErrorScreen'
import { ALL_SLICES } from '../shared/mirror'

// Rust's log reaches the webview's console only in a debug build.
if (import.meta.env.DEV) attachConsole().catch(() => {})

// Apply the persisted theme before React's first paint. App keeps it in sync.
document.documentElement.dataset.theme = useAppStore.getState().theme
// Slow storage or a rendering error must still leave a visible window.
setTimeout(showMainWindow, 1200)

/** The whole window failed, so the bar with its Close button comes along. */
const windowError = (message: string, retry: () => void) => (
  <div className="grid h-dvh grid-rows-[32px_minmax(0,1fr)] bg-bg">
    <TitleBar />
    <ErrorScreen title="Something went wrong" message={message} retry={retry} />
  </div>
)

bootstrapMirror(ALL_SLICES, () => <App />, { loading: <StartupLoader />, fallback: windowError })
