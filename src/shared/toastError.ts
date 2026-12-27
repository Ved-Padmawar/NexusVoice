import { toast } from 'sonner'
import { extractErrorMessage } from './errors'

/** Show why something failed: Rust's own message, or `fallback` without one. */
export const toastError = (e: unknown, fallback: string) => { toast.error(extractErrorMessage(e, fallback)) }
