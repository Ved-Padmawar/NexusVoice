import { commands } from './bindings'

function describe(context: unknown): string | null {
  if (context === undefined) return null
  if (typeof context === 'string') return context
  // An Error's own fields don't survive JSON.
  if (context instanceof Error) return context.stack ?? context.message
  try {
    return JSON.stringify(context)
  } catch {
    return String(context)
  }
}

/** Sends UI errors to Rust's log file. Use instead of `console.*`; a failed
 *  forward is dropped, never thrown. */
export const logger = {
  error(message: string, context?: unknown) {
    commands.logFrontend('error', message, describe(context)).catch(() => {})
  },
}

/** Log what no code caught, which otherwise reaches only the webview's console. */
export function logUncaughtErrors() {
  // Only real errors: Chromium also reports a harmless ResizeObserver notice here.
  window.addEventListener('error', ({ error }) => { if (error) logger.error('uncaught error', error) })
  window.addEventListener('unhandledrejection', ({ reason }) => logger.error('unhandled rejection', reason))
}
