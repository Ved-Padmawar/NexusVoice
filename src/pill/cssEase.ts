/** CSS's `ease` timing, cubic-bezier(0.25, 0.1, 0.25, 1), at `progress` 0-1. */
export function cssEase(progress: number) {
  // Both control points have x = 0.25. Bisect for the point on the curve there.
  let low = 0
  let high = 1
  for (let i = 0; i < 12; i++) {
    const mid = (low + high) / 2
    if (0.75 * mid * (1 - mid) + mid ** 3 < progress) low = mid
    else high = mid
  }
  const t = (low + high) / 2
  return 0.3 * t * (1 - t) ** 2 + 3 * t ** 2 * (1 - t) + t ** 3
}
