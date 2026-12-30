import { toast } from 'sonner'
import { commands } from './bindings'

/** Copy `text`, or say it failed. A `secret` stays out of Windows' clipboard history. */
export async function copyText(text: string, { secret = false } = {}) {
  try {
    await (secret ? commands.copySecret(text) : navigator.clipboard.writeText(text))
  } catch {
    toast.error('Could not copy to the clipboard')
  }
}
