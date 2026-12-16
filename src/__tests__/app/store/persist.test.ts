/**
 * The persist layer: what survives a restart, and how an old persisted blob is
 * brought forward. Both are silent when wrong — a stale pref renders nothing,
 * and a leaked field creates a second source of truth.
 */
import { describe, it, expect, vi } from 'vitest'
import { useAppStore } from '../../../app/store/useAppStore'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }))

const options = useAppStore.persist.getOptions()
const migrate = (blob: unknown, from: number) => options.migrate!(blob, from) as unknown as Record<string, unknown>
const partialize = options.partialize!

describe('persist — migrate', () => {
  it('moves a retired window theme to the default', () => {
    // Indigo and Orchid were retired after v3, so they arrive from v3 blobs too.
    for (const theme of ['abyss', 'pine', 'indigo', 'orchid']) {
      expect(migrate({ theme }, 3)).toEqual({ theme: 'steel' })
    }
  })

  it('survives an empty or partial persisted blob', () => {
    // A truncated write must not throw and block startup.
    expect(() => migrate({}, 0)).not.toThrow()
    expect(() => migrate({ theme: 'steel' }, 0)).not.toThrow()
  })
})

describe('persist — partialize', () => {
  const persisted = () => partialize(useAppStore.getState()) as Record<string, unknown>

  it('persists exactly the UI preferences', () => {
    expect(Object.keys(persisted()).sort()).toEqual([
      'activeRoute',
      'activeSettingsTab',
      'cudaOfferSeen',
      'modelChosen',
      'theme',
    ])
  })

  it('never persists transient or in-flight state', () => {
    // Rehydrating any of these would show a dead error banner or an open
    // dialog on a fresh launch.
    useAppStore.setState({ startupError: 'disk is full', starting: true, cudaError: 'offline', cudaOfferOpen: true })
    for (const key of ['startupError', 'starting', 'cudaError', 'cudaOfferOpen', 'updateStatus']) {
      expect(Object.keys(persisted()), `${key} must not be persisted`).not.toContain(key)
    }
  })
})
