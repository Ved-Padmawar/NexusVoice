import { commands } from '../shared/bindings'

/** Windows passes clicks through everywhere but `target`, and everywhere
 *  without one. */
export function setHitbox(target: Element | null) {
  const { x, y, width, height } = target?.getBoundingClientRect() ?? new DOMRect()
  commands.setPillHitbox({ x, y, width, height }).catch(() => {})
}
