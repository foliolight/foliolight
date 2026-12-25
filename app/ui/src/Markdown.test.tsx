// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import { Markdown } from './Markdown'

const draw = (text: string) => {
  const box = document.createElement('div')
  // The string is React's own escaped output, parsed here to look at it.
  box.innerHTML = renderToStaticMarkup(<Markdown text={text} />)
  return box
}

describe('Markdown', () => {
  it('draws the common forms', () => {
    const box = draw(
      '## Heading\n\nOne **bold** and *soft* with `code`.\n\n- first\n  - inner\n- second\n\n1. one\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n```\n<pre>\n```',
    )
    expect(box.querySelector('strong')?.textContent).toBe('bold')
    expect(box.querySelector('em')?.textContent).toBe('soft')
    expect([...box.querySelectorAll('ul li')].map((li) => li.textContent)).toEqual(['first', 'inner', 'second'])
    expect(box.querySelectorAll('ol li')).toHaveLength(1)
    expect(box.querySelectorAll('th')).toHaveLength(2)
    expect(box.querySelectorAll('td')).toHaveLength(2)
    expect(box.querySelector('pre')?.textContent).toBe('<pre>')
    expect(box.querySelector('.md-heading')?.textContent).toBe('Heading')
  })

  it('keeps a row of dashes, and tells code from a sentence about it', () => {
    const box = draw('| a |\n|---|\n| - |\n\n```x``` is inline\n\nafter')
    expect([...box.querySelectorAll('td')].map((td) => td.textContent)).toEqual(['-'])
    expect(box.querySelector('pre')).toBeNull()
    expect(box.textContent).toContain('after')
  })

  it('does not join a numbered list to a bulleted one', () => {
    const box = draw('- a\n  1. inner\n- b\n1. one')
    expect(box.querySelectorAll('ul li')).toHaveLength(3)
    expect(box.querySelectorAll('ol li')).toHaveLength(1)
  })

  it('keeps markup as text and fetches nothing', () => {
    const hostile = [
      '<script>alert(1)</script>',
      '"><img src=x onerror=alert(1)>',
      '![seen](https://example.org/beacon.png)',
      '[press](javascript:alert(1))',
      '[here](https://example.org/"onmouseover="alert(1))',
      '<a href="https://example.org">raw</a>',
    ].join('\n\n')
    const box = draw(hostile)
    expect(box.querySelectorAll('script, img, a, iframe, [onerror], [onmouseover], [src], [href]')).toHaveLength(0)
    expect(box.textContent).toContain('<script>alert(1)</script>')
    expect(box.textContent).toContain('[Picture: seen]')
  })

  it('takes a long run of opening marks without stalling', () => {
    const start = performance.now()
    draw('['.repeat(50_000) + '*'.repeat(50_000) + '!['.repeat(20_000) + '`')
    expect(performance.now() - start).toBeLessThan(2000)
  })
})
