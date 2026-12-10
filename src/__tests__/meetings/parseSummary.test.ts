import { describe, it, expect } from 'vitest'
import { parseSummary } from '../../meetings/parseSummary'

describe('parseSummary', () => {
  it('reads headings, grouped bullets (tasks included) and wrapped paragraphs', () => {
    const markdown = '## Summary\nThe team agreed\nto ship.\n\n## Action items\n- [ ] Write docs\n* Book a room\n- [x] Send notes\n### Not a heading'
    expect(parseSummary(markdown)).toEqual([
      { kind: 'heading', text: 'Summary' },
      { kind: 'paragraph', text: 'The team agreed to ship.' },
      { kind: 'heading', text: 'Action items' },
      { kind: 'list', items: ['Write docs', 'Book a room', 'Send notes'] },
      { kind: 'paragraph', text: '### Not a heading' },
    ])
  })
})
