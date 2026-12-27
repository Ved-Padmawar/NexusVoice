import { commands } from './bindings'
import { toastError } from './toastError'

/** Restart the app. Rust refuses while a dictation is still being recorded or transcribed. */
export async function relaunchApp() {
  try {
    await commands.relaunchApp()
  } catch (e) {
    toastError(e, 'Could not restart')
  }
}
