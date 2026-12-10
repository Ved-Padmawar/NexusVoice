import { useState } from 'react'
import { describe, it, expect } from 'vitest'
import { fireEvent, render, screen } from '@testing-library/react'
import { Tabs } from '../../shared/ui/Tabs'

const OPTIONS = [
  { value: 'a', label: 'A' },
  { value: 'b', label: 'B' },
  { value: 'c', label: 'C' },
] as const

function Harness() {
  const [value, setValue] = useState<'a' | 'b' | 'c'>('a')
  return <Tabs name="t" aria-label="Tabs" value={value} options={OPTIONS} onChange={setValue} />
}

describe('Tabs', () => {
  it('moves selection and focus with the arrow, Home and End keys, wrapping at the ends', () => {
    render(<Harness />)
    const list = screen.getByRole('tablist')
    const selected = () => screen.getByRole('tab', { selected: true })

    fireEvent.keyDown(list, { key: 'ArrowLeft' })
    expect(selected()).toHaveTextContent('C')
    expect(selected()).toHaveFocus()
    expect(selected()).toHaveAttribute('tabindex', '0')
    expect(screen.getByRole('tab', { name: 'A' })).toHaveAttribute('tabindex', '-1')

    fireEvent.keyDown(list, { key: 'ArrowRight' })
    expect(selected()).toHaveTextContent('A')
    fireEvent.keyDown(list, { key: 'End' })
    expect(selected()).toHaveTextContent('C')
    fireEvent.keyDown(list, { key: 'Home' })
    expect(selected()).toHaveTextContent('A')
  })
})
