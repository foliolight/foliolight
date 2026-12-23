// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

export interface Piece {
  text: string
  /** Not in the other text. */
  differs: boolean
}

/** Above this, what lies between the first and last difference is marked whole. */
const MOST_STEPS = 1_000_000

const words = (text: string) => text.match(/\s+|[\p{L}\p{N}]+|[^\s\p{L}\p{N}]/gu) ?? []

function pieces(parts: [string, boolean][]): Piece[] {
  const joined: Piece[] = []
  for (const [text, differs] of parts) {
    const last = joined.at(-1)
    if (last?.differs === differs) last.text += text
    else joined.push({ text, differs })
  }
  return joined
}

/** Mark the words of two texts that are not in both, keeping their order. */
export function wordDifferences(one: string, two: string): [Piece[], Piece[]] {
  const [a, b] = [words(one), words(two)]
  let start = 0
  while (start < a.length && start < b.length && a[start] === b[start]) start += 1
  let end = 0
  while (end < a.length - start && end < b.length - start && a.at(-1 - end) === b.at(-1 - end)) end += 1
  const [left, right] = [a.slice(start, a.length - end), b.slice(start, b.length - end)]
  const inBoth: [Set<number>, Set<number>] = [new Set(), new Set()]
  if (left.length * right.length <= MOST_STEPS) {
    // The longest run of shared words, counted from each pair of positions on.
    const wide = right.length + 1
    const longest = new Uint32Array((left.length + 1) * wide)
    const at = (i: number, j: number) => longest[i * wide + j] ?? 0
    for (let i = left.length - 1; i >= 0; i -= 1) {
      for (let j = right.length - 1; j >= 0; j -= 1) {
        longest[i * wide + j] = left[i] === right[j] ? at(i + 1, j + 1) + 1 : Math.max(at(i + 1, j), at(i, j + 1))
      }
    }
    for (let i = 0, j = 0; i < left.length && j < right.length; ) {
      if (left[i] === right[j]) {
        inBoth[0].add(i)
        inBoth[1].add(j)
        i += 1
        j += 1
      } else if (at(i + 1, j) >= at(i, j + 1)) i += 1
      else j += 1
    }
  }
  const marked = (all: string[], middle: string[], shared: Set<number>) =>
    pieces([
      ...all.slice(0, start).map((t): [string, boolean] => [t, false]),
      ...middle.map((t, i): [string, boolean] => [t, !shared.has(i)]),
      ...all.slice(all.length - end).map((t): [string, boolean] => [t, false]),
    ])
  return [marked(a, left, inBoth[0]), marked(b, right, inBoth[1])]
}
