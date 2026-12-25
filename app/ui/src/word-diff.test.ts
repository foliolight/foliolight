// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { describe, expect, it } from 'vitest'
import { wordDifferences, type Piece } from './word-diff'

const show = (pieces: Piece[]) => pieces.map((p) => (p.differs ? `[${p.text}]` : p.text)).join('')
const middle = (word: string) => Array.from({ length: 1500 }, (_, i) => `${word}${i}`).join(' ')
const both = (one: string, two: string) => wordDifferences(one, two).map(show)

describe('wordDifferences', () => {
  it('marks only the words that changed', () => {
    expect(both('Keys rotate every 90 days.', 'Keys rotate every 30 days.')).toEqual([
      'Keys rotate every [90] days.',
      'Keys rotate every [30] days.',
    ])
    expect(both('a b c d', 'a c x d')).toEqual(['a [b ]c d', 'a c[ x] d'])
  })

  it('handles texts that are the same, empty or have nothing in common', () => {
    expect(both('same text', 'same text')).toEqual(['same text', 'same text'])
    expect(both('', 'new')).toEqual(['', '[new]'])
    expect(both('one', 'two')).toEqual(['[one]', '[two]'])
    expect(both('a a', 'a')).toEqual(['a[ a]', 'a'])
  })

  it('never loses or adds a character', () => {
    const one = 'Größe: 5 µm; "x" 👩‍💻\n\tend '
    const two = 'Größe: 7 µm; x 👩‍💻\n end'
    const [a, b] = wordDifferences(one, two)
    expect(a.map((p) => p.text).join('')).toBe(one)
    expect(b.map((p) => p.text).join('')).toBe(two)
  })

  it('marks the whole middle of very long texts', () => {
    const [a] = wordDifferences(`same ${middle('a')} end`, `same ${middle('b')} end`)
    expect(a.map((p) => p.differs)).toEqual([false, true, false])
  })
})
