import { toast } from 'sonner'

/** Copies `text`; `done` is the success toast, left out for a caller that shows its own feedback. */
export function copyToClipboard(text: string, done?: string) {
  navigator.clipboard.writeText(text).then(
    () => { if (done) toast.success(done) },
    () => toast.error('Could not copy to the clipboard'),
  )
}
