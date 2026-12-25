// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { useEffect, useRef, useState, type Ref } from 'react'
import { asProblem, call } from './api'
import { CaretDownIcon, CaretUpIcon, MagnifyingGlassIcon } from './icons'
import { IconButton } from './parts'
import type { Hit } from './types'

/** Find text in the open file. Results are visited one at a time. */
export function FindBar(props: {
  session: number
  disabled: boolean
  inputRef: Ref<HTMLInputElement>
  onHit: (hit: Hit, text: string) => void
}) {
  const { session, onHit } = props
  const [query, setQuery] = useState('')
  const [found, setFound] = useState<{ query: string; hits: Hit[]; more: boolean } | null>(null)
  const [at, setAt] = useState(0)
  const [busy, setBusy] = useState(false)
  const [failed, setFailed] = useState(false)
  const latest = useRef(0)

  useEffect(() => {
    // Leaving the file stops a search that is still running.
    return () => void call('stopSearch', { session }).catch(() => undefined)
  }, [session])

  const visit = (hits: Hit[], index: number, text: string) => {
    const next = (index + hits.length) % hits.length
    const hit = hits[next]
    setAt(next)
    if (hit) onHit(hit, text)
  }

  const run = async (backwards: boolean) => {
    const wanted = query.trim()
    if (!wanted) return
    if (found?.query === wanted) {
      if (found.hits.length > 0) visit(found.hits, at + (backwards ? -1 : 1), wanted)
      return
    }
    latest.current += 1
    const mine = latest.current
    setBusy(true)
    setFailed(false)
    try {
      const answer = await call<{ hits: Hit[]; more: boolean }>('search', { session, query: wanted })
      if (mine !== latest.current) return
      setFound({ query: wanted, ...answer })
      if (answer.hits.length > 0) visit(answer.hits, 0, wanted)
    } catch (error) {
      if (mine === latest.current && asProblem(error).code !== 'cancelled') setFailed(true)
    }
    if (mine === latest.current) setBusy(false)
  }

  const current = found && found.query === query.trim() ? found : null
  let says = ''
  if (busy) says = 'Searching...'
  else if (failed) says = 'The search did not finish'
  else if (current?.hits.length === 0) says = 'No matches'
  else if (current) {
    says = `${(at + 1).toLocaleString()} of ${current.hits.length.toLocaleString()}${current.more ? ' or more' : ''}`
  }
  const none = !current || current.hits.length === 0
  return (
    <form
      className="find"
      role="search"
      onSubmit={(event) => {
        event.preventDefault()
        void run(false)
      }}
    >
      <MagnifyingGlassIcon aria-hidden />
      <input
        ref={props.inputRef}
        type="search"
        aria-label="Find in this file"
        placeholder="Find in this file"
        title="Find in this file (Ctrl+F)"
        disabled={props.disabled}
        value={query}
        onChange={(event) => setQuery(event.target.value)}
        onKeyDown={(event) => {
          if (event.key !== 'Enter' || !event.shiftKey) return
          event.preventDefault()
          void run(true)
        }}
      />
      <span className="find-count" role="status">
        {says}
      </span>
      <IconButton small label="Previous match" disabled={none} onClick={() => void run(true)}>
        <CaretUpIcon aria-hidden />
      </IconButton>
      <IconButton small label="Next match" disabled={none} onClick={() => void run(false)}>
        <CaretDownIcon aria-hidden />
      </IconButton>
    </form>
  )
}
