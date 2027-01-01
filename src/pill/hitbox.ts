import { commands } from '../shared/bindings'

/** Clicks pass through the window everywhere but `target`, and everywhere
 *  without one. */
export function setHitbox(target: Element | null) {
  const { x, y, width, height } = target?.getBoundingClientRect() ?? new DOMRect()
  commands.setPillHitbox({ x, y, width, height }).catch(() => {})
}
