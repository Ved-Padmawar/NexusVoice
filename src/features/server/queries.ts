import { toast } from 'sonner'
import { useSlice } from '../../shared/mirror'
import { useChoice } from '../../shared/useChoice'
import { commands, type Link } from '../../shared/bindings'
import { extractErrorMessage } from '../../shared/errors'

const CONNECTING: Link = { kind: 'connecting' }

const saveUsed = (id: number | null) => commands.useServer(id)
const saveFailed = (e: unknown) => toast.error(extractErrorMessage(e, 'Could not switch where NexusVoice transcribes'))

/** Where recordings are transcribed: `server`, or this PC while it is null. */
export function useTranscribeOn() {
  const { using, saved } = useSlice('settings', settings => settings.server)
  const status = useSlice('server', server => server)
  const { pending, choose } = useChoice('settings', 'server.using', saveUsed, saveFailed)
  const id = pending ? pending.value : using
  return {
    server: saved.find(server => server.id === id) ?? null,
    // The connection follows the choice; until it does, it is about the last one.
    link: status.id === id ? status.link : CONNECTING,
    choose,
  }
}

/** Whether a server transcribes instead of this PC. */
export function useOnServer() {
  return useSlice('settings', settings => settings.server.using !== null)
}

/** What the computer that transcribes is called. */
export function useComputerName() {
  return useSlice('settings', ({ server }) => server.saved.find(saved => saved.id === server.using)?.name ?? 'this PC')
}
