import { attachConsole } from '@tauri-apps/plugin-log'
import '../index.css'
import App, { StartupLoader } from './App.tsx'
import { showMainWindow } from './showMainWindow'
import { bootstrapMirror } from './mirrorBootstrap'
import { ALL_SLICES } from './mirror'

attachConsole().catch(() => {})

// Slow storage or a rendering error must still leave a visible window.
setTimeout(showMainWindow, 1200)

bootstrapMirror(ALL_SLICES, () => <App />, { loading: <StartupLoader /> })
