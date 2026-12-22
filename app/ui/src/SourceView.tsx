// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { useCallback, useEffect, useRef, useState, type Ref } from 'react'
import { call } from './api'
import { highlight } from './highlight'
import type { Status } from './types'
import { pixels, useWindow } from './window'
import { count } from './words'

const PAGE = 200

interface Line {
  text: string
  shortened: boolean
}

export function SourceView(props: {
  status: Status
  textScale: number
  /** A line to show, such as a search result. The number makes repeats count. */
  target: { line: number; ask: number } | null
  goToRef: Ref<HTMLInputElement>
}) {
  const { status, target } = props
  const { session } = status
  const [lines, setLines] = useState<ReadonlyMap<number, Line>>(new Map())
  const [total, setTotal] = useState<number | null>(null)
  const [marked, setMarked] = useState(0)
  const [wanted, setWanted] = useState('')
  /** A line asked for before the lines were counted. */
  const [waiting, setWaiting] = useState(0)
  const asked = useRef(new Set<number>())
  const rowHeight = Math.round(pixels(1.25, props.textScale))
  const list = useWindow(total ?? 0, rowHeight)
  const { show, first, last } = list

  const load = useCallback(
    async (page: number) => {
      if (asked.current.has(page)) return
      asked.current.add(page)
      try {
        const answer = await call<{ total: number; lines: (Line & { number: number })[] }>('lines', {
          session,
          first: page * PAGE + 1,
          count: PAGE,
        })
        setTotal(answer.total)
        setLines((all) => {
          const next = new Map(all)
          for (const line of answer.lines) next.set(line.number, line)
          return next
        })
      } catch {
        asked.current.delete(page)
      }
    },
    [session],
  )

  useEffect(() => {
    for (let page = Math.floor(first / PAGE); page <= Math.floor(last / PAGE); page += 1) {
      void load(page)
    }
  }, [first, last, load])

  const goTo = useCallback(
    (line: number) => {
      if (total === null) {
        setWaiting(line)
        return
      }
      const to = Math.max(1, Math.min(line, total))
      setMarked(to)
      show(Math.min(total - 1, to + 4))
      show(Math.max(0, to - 5))
    },
    [show, total],
  )

  const ready = total !== null
  useEffect(() => {
    if (!ready) return
    if (waiting) goTo(waiting)
    else if (target) goTo(target.line)
    setWaiting(0)
    // Only a new target moves the view, not every scroll.
    // eslint-disable-next-line react/exhaustive-deps
  }, [target, ready])

  const digits = String(total ?? 0).length
  const drawn = Array.from({ length: Math.max(0, last - first) }, (_, i) => first + i)
  return (
    <div className="source">
      <form
        className="source-bar"
        onSubmit={(event) => {
          event.preventDefault()
          const line = Number.parseInt(wanted.replaceAll(/\D/g, ''), 10)
          if (line) goTo(line)
        }}
      >
        <label htmlFor="go-to-line">Go to line</label>
        <input
          id="go-to-line"
          ref={props.goToRef}
          className="short"
          inputMode="numeric"
          value={wanted}
          onChange={(event) => setWanted(event.target.value)}
        />
        <button type="submit" className="button small">
          Go
        </button>
        <span className="quiet">{total === null ? 'Counting lines...' : count(total, 'line')}</span>
      </form>
      <div
        ref={list.scroller}
        className="lines"
        role="region"
        aria-label="Source text"
        // The region scrolls, so it must be reachable with the keyboard.
        // eslint-disable-next-line jsx-a11y/no-noninteractive-tabindex
        tabIndex={0}
      >
        <div className="lines-area" style={{ height: list.height }}>
          {drawn.map((index) => {
            const line = lines.get(index + 1)
            return (
              <div
                key={index}
                className={index + 1 === marked ? 'line marked' : 'line'}
                style={{ height: rowHeight, transform: `translateY(${list.top(index)}px)` }}
              >
                <span className="line-number" style={{ minWidth: `${digits + 2}ch` }}>
                  {index + 1}
                </span>
                <code>
                  {line &&
                    highlight(line.text, status.format).map((piece, i) => (
                      <span key={`${i}-${piece.text.length}`} className={piece.kind ? `code-${piece.kind}` : undefined}>
                        {piece.text}
                      </span>
                    ))}
                  {line?.shortened && <span className="row-note"> (line continues)</span>}
                </code>
              </div>
            )
          })}
        </div>
      </div>
    </div>
  )
}
