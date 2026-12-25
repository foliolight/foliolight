// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { describe, expect, it } from 'vitest'
import { apart, countOn, group, inScope, splitTags, summary, type ReviewComment } from './comment-model'

const comment = (address: string, more: Partial<ReviewComment> = {}): ReviewComment => ({
  id: address,
  title: address,
  wholeFile: address === '',
  state: 'attached',
  address,
  line: address.length,
  now: null,
  excerpt: null,
  text: 'x',
  author: '',
  created: '2026-10-01T00:00:00Z',
  updated: '2026-10-01T00:00:00Z',
  status: 'open',
  severity: null,
  tags: [],
  seenIn: [],
  ...more,
})

const all = [
  comment('/items/12'),
  comment('/items/1/name'),
  comment('/items/1'),
  comment(''),
  comment('', { id: 'lost', state: 'orphaned', wholeFile: false }),
  comment('/items/2', { state: 'changed', status: 'resolved' }),
]

describe('comments in the window', () => {
  it('belong to a place and what is inside it, not to its neighbour', () => {
    const spot = { address: '/items/1', title: '', view: null }
    const found = group(all, spot, 'all')
    expect(found.here.map((c) => c.address)).toEqual(['/items/1', '/items/1/name'])
    expect(found.file.map((c) => c.address)).toEqual(['', '/items/2', '/items/12'])
    expect(found.lost.map((c) => c.id)).toEqual(['lost'])
    expect(group(all, null, 'resolved').file).toHaveLength(1)
  })

  it('are listed for one record, for the whole document, or all', () => {
    const spot = { address: '/items/1', title: '', view: null }
    expect(inScope(all, spot, 'record').map((c) => c.address)).toEqual(['/items/1/name', '/items/1'])
    expect(inScope(all, spot, 'document').map((c) => c.id)).toEqual([''])
    expect(inScope(all, spot, 'all')).toHaveLength(6)
    expect(inScope(all, null, 'record')).toEqual([])
  })

  it('are counted on closed rows for all that is inside', () => {
    expect(countOn(all, '/items/1', false)).toBe(2)
    expect(countOn(all, '/items/1', true)).toBe(1)
    expect(countOn(all, '/items', false)).toBe(4)
    expect(countOn(all, '', false)).toBe(0)
  })

  it('are summed up in words', () => {
    expect(summary(all)).toBe('6 comments (1 changed, 1 not found)')
    expect(summary([comment('/a')])).toBe('1 comment')
    expect(summary([])).toBe('')
  })

  it('show where the content differs', () => {
    const start = 'uuid: 1; title: a long title that is the same in both; status: '
    const found = apart(`${start}open`, `${start}closed`)
    expect(found).toEqual({ before: '…the same in both; status: open', after: '…the same in both; status: closed' })
    expect(apart('a b', 'a c')).toEqual({ before: 'a b', after: 'a c' })
    expect(apart(start, start)).toBeNull()
  })

  it('have each tag once', () => {
    expect(splitTags(' a, b ,, a')).toEqual(['a', 'b'])
  })
})
