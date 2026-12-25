import { commands } from '../shared/bindings'

let shown = false
export function showMainWindow() {
  if (shown) return
  shown = true
  void commands.revealMainWindow().catch(() => { shown = false })
}
