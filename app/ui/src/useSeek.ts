// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { useCallback, useEffect, useRef, useState } from 'react'
import { freshAsk, tableAt, type TableAsk } from './DataTable'
import type { Hit } from './types'
import { ask } from './useAnswer'
import type { Place, Section, ViewAnswer } from './view-types'

/** A search result to show in the view. */
export interface Seek {
  hit: Hit
  /** What was searched for. */
  text: string
  /** Counts up, so that the same result can be asked for again. */
  ask: number
  /** The file and view it was asked in. It means nothing to another. */
  in: string
}

/** What became of it. */
export interface Found {
  /** Where the view went. Null when it stayed. */
  place: Place | null
  /** `hidden`: the filters leave the record out. `absent`: the view does. */
  outcome: 'shown' | 'hidden' | 'absent' | 'failed'
  /** The keyboard goes there too, because the button that led here is gone. */
  focus: boolean
}

interface Context {
  session: number
  view: ViewAnswer
  /** Every section, also those inside others. */
  sections: Section[]
  page: string | undefined
  asked: (section: Section) => TableAsk
  /** Show a page, and what one of its tables is asked for when that changes. */
  go: (place: Place, asked: TableAsk | null) => void
}

/** Moves a view to the part that shows a search result. */
export function useSeek(seek: Seek | null, context: Context) {
  const [found, setFound] = useState<Found | null>(null)
  const latest = useRef(context)
  useEffect(() => {
    latest.current = context
  })
  // Only the last result asked for moves the view, however late others arrive.
  const turn = useRef(0)

  const tableFor = useCallback(
    (place: Place, asked: TableAsk | null, stopped: () => boolean): Promise<TableAsk | null> => {
      const { session, view, sections, ...now } = latest.current
      const section = sections.find((s) => s.id === place.section)
      if (!section?.dataset || place.row === undefined) return Promise.resolve(null)
      return tableAt(session, view.about.id, section, section.dataset, asked ?? now.asked(section), place.row, stopped)
    },
    [],
  )

  useEffect(() => {
    turn.current += 1
    const mine = turn.current
    const stopped = () => mine !== turn.current
    if (!seek) {
      setFound(null)
      return
    }
    const settle = (outcome: Found['outcome'], place: Place | null, asked: TableAsk | null = null) => {
      if (stopped()) return
      if (place) latest.current.go(place, asked)
      setFound({ outcome, place, focus: false })
    }
    const look = async () => {
      const { session, view, page } = latest.current
      const { offset, line } = seek.hit
      const args = { session, view: view.about.id, offset, line, text: seek.text }
      const { places } = await ask<{ places: Place[] }>('shownAt', args, undefined, stopped)
      if (stopped()) return
      const here = (p: Place) => !p.page || p.page === page
      const near = [...places.filter(here), ...places.filter((p) => !here(p))]
      let hidden: Place | null = null
      for (const place of near.filter((p) => p.shown)) {
        if (place.kind !== 'row') {
          settle('shown', place)
          return
        }
        // One table after another, as the first that lists it is enough.
        // eslint-disable-next-line no-await-in-loop
        const asked = await tableFor(place, null, stopped)
        if (stopped()) return
        if (asked) {
          settle('shown', place, asked)
          return
        }
        hidden ??= place
      }
      if (hidden) {
        settle('hidden', hidden)
        return
      }
      for (const place of near) {
        // eslint-disable-next-line no-await-in-loop
        const asked = place.kind === 'row' ? await tableFor(place, null, stopped) : null
        if (stopped()) return
        if (asked || place.kind !== 'row') {
          settle('absent', place, asked)
          return
        }
      }
      settle('absent', null)
    }
    look().catch(() => settle('failed', null))
    return () => {
      turn.current += 1
    }
  }, [seek, tableFor])

  /** Lift what hides the record that was found. */
  const showRecord = async () => {
    const place = found?.place
    const { sections } = latest.current
    const section = sections.find((s) => s.id === place?.section)
    if (!place || !section) return
    turn.current += 1
    const mine = turn.current
    const stopped = () => mine !== turn.current
    try {
      const asked =
        (await tableFor(place, freshAsk(section), stopped)) ??
        // The table's own filter leaves it out.
        (await tableFor(place, freshAsk(section, []), stopped))
      if (stopped()) return
      if (asked) latest.current.go(place, asked)
      setFound({ outcome: asked ? 'shown' : 'failed', place: asked && place, focus: true })
    } catch {
      if (!stopped()) setFound({ outcome: 'failed', place: null, focus: false })
    }
  }

  const clear = useCallback(() => {
    turn.current += 1
    setFound(null)
  }, [])
  return { found, showRecord, clear }
}
