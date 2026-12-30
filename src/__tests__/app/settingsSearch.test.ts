import { expect, it } from 'vitest'
import { findSettings } from '../../app/settingsSearch'

const titles = (query: string) => findSettings(query).map(found => found.title)

it('finds a setting by a mistyped word, only when nothing matches exactly', () => {
  expect(titles('micorphone')).toContain('Microphone')
  expect(titles('change the languge')).toEqual(['Language'])
  expect(titles('zzzz')).toEqual([])
})

it('puts what is named first, before what only mentions the word', () => {
  expect(titles('pill')[0]).toBe('Pill')
  expect(titles('live')[0]).toBe('Live transcript')
  expect(titles('text').indexOf('Text size')).toBeLessThan(titles('text').indexOf('Live transcript'))
})
