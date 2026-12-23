// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { useCallback, useEffect, useLayoutEffect, useRef, useState, type RefObject } from 'react'

/** Browsers cannot scroll an area much taller than this. */
const TALLEST = 8_000_000

export interface Windowed {
  /** Put this on the scrolling element. */
  scroller: RefObject<HTMLDivElement | null>
  /** Height of the inner element, in pixels. */
  height: number
  first: number
  last: number
  top: (index: number) => number
  /** Bring a row into view, or a few rows together. */
  show: (index: number, through?: number) => void
  page: number
}

/**
 * Work out which rows of a long list to draw. Very long lists are squeezed
 * into the tallest area the browser can scroll, and the wheel still moves by
 * the usual distance.
 */
export function useWindow(rows: number, rowHeight: number): Windowed {
  const scroller = useRef<HTMLDivElement>(null)
  const [view, setView] = useState({ at: 0, height: 600 })
  const real = rows * rowHeight
  const height = Math.min(real, TALLEST)
  const squeezed = real > TALLEST
  const most = Math.max(0, real - view.height)
  const ratio = squeezed ? most / Math.max(1, height - view.height) : 1
  const at = Math.min(view.at, most)
  // A scroll event that only repeats a move already made is ignored.
  const expected = useRef(-1)
  // The rows last asked for, until the user scrolls away.
  const kept = useRef<[number, number] | null>(null)

  const move = useCallback(
    (to: number) => {
      const element = scroller.current
      if (!element) return
      const next = Math.max(0, Math.min(to, most))
      element.scrollTop = next / ratio
      expected.current = element.scrollTop
      setView((v) => ({ ...v, at: next }))
    },
    [most, ratio],
  )

  useEffect(() => {
    const element = scroller.current
    if (!element) return
    const onScroll = () => {
      if (Math.abs(element.scrollTop - expected.current) < 1) return
      expected.current = -1
      kept.current = null
      setView((v) => ({ ...v, at: element.scrollTop * ratio }))
    }
    const onWheel = (event: WheelEvent) => {
      if (!squeezed || event.ctrlKey || Math.abs(event.deltaX) > Math.abs(event.deltaY)) return
      event.preventDefault()
      const step = event.deltaMode === 1 ? rowHeight : 1
      move(at + event.deltaY * step)
    }
    element.addEventListener('scroll', onScroll, { passive: true })
    element.addEventListener('wheel', onWheel, { passive: false })
    return () => {
      element.removeEventListener('scroll', onScroll)
      element.removeEventListener('wheel', onWheel)
    }
  }, [at, move, ratio, rowHeight, squeezed])

  useLayoutEffect(() => {
    const element = scroller.current
    if (!element) return
    const measure = () => setView((v) => ({ ...v, height: element.clientHeight }))
    measure()
    const observer = new ResizeObserver(measure)
    observer.observe(element)
    return () => observer.disconnect()
  }, [])

  const show = useCallback(
    (index: number, through = index) => {
      kept.current = [index, through]
      const top = index * rowHeight
      const bottom = (through + 1) * rowHeight
      if (top < at) move(top)
      else if (bottom > at + view.height) move(Math.min(top, bottom - view.height))
    },
    [at, move, rowHeight, view.height],
  )

  // A notice that arrives late takes space, and must not hide those rows.
  useEffect(() => {
    if (kept.current) show(...kept.current)
    // Only a change of size, never a change of position.
    // eslint-disable-next-line react/exhaustive-deps
  }, [view.height])

  const extra = 6
  const first = Math.max(0, Math.floor(at / rowHeight) - extra)
  const last = Math.min(rows, Math.ceil((at + view.height) / rowHeight) + extra)
  // Rows are placed around the scroll position, which is exact at any size.
  const shift = squeezed ? at - at / ratio : 0
  return {
    scroller,
    height,
    first,
    last,
    top: (index) => index * rowHeight - shift,
    show,
    page: Math.max(1, Math.floor(view.height / rowHeight) - 1),
  }
}

/** The size of a design token in pixels at the current text size. */
export function pixels(rem: number, textScale: number): number {
  const root = Number.parseFloat(getComputedStyle(document.documentElement).fontSize) || 16
  return (rem * root * textScale) / 100
}
