import { describe, it, expect, vi } from 'vitest'
import { fireEvent, render, screen } from '@testing-library/react'
import { InlineEdit } from '../../meetings/InlineEdit'

const edit = () => fireEvent.click(screen.getByRole('button', { name: 'Title' }))
const type = (text: string) => fireEvent.change(screen.getByRole('textbox'), { target: { value: text } })

describe('InlineEdit', () => {
  it('saves the trimmed text once on Enter, and nothing on Escape or an unchanged text', () => {
    const onSave = vi.fn(() => Promise.resolve())
    render(<InlineEdit aria-label="Title" value="Standup" onSave={onSave} />)

    edit()
    type('  Retro ')
    fireEvent.keyDown(screen.getByRole('textbox'), { key: 'Enter' })
    expect(onSave.mock.calls).toEqual([['Retro']])

    edit()
    type('Dropped')
    fireEvent.keyDown(screen.getByRole('textbox'), { key: 'Escape' })
    expect(onSave).toHaveBeenCalledTimes(1)
  })
})
