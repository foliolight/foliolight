// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

// Values that stand for something else: a file kept inside the document, the
// identifier of another item, or a link to a file.

import { useContext, useState } from 'react'
import { LinksContext } from './links'
import { CopyButton } from './parts'
import { useAnswer } from './useAnswer'
import type { CrossLink, Json } from './view-types'
import { failureText, fileSize } from './words'

interface Embedded {
  embedded: true
  name: string | null
  type: string | null
  bytes?: number
  picture?: { type: string; data: string; width: number | null; height: number | null }
  problem?: string
}

export function isEmbedded(value: Json): boolean {
  return typeof value === 'object' && value !== null && !Array.isArray(value) && value['embedded'] === true
}

export function EmbeddedFile({ value }: { value: Json }) {
  const file = value as unknown as Embedded
  const name = file.name ?? 'Unnamed file'
  const size = file.bytes === undefined ? '' : `, ${fileSize(file.bytes)}`
  return (
    <figure className="embedded">
      {file.picture && <img src={`data:${file.picture.type};base64,${file.picture.data}`} alt={name} />}
      <figcaption>
        {name}
        {file.type ? `, ${file.type}` : ''}
        {size}
      </figcaption>
      {file.problem && <p className="quiet">{failureText(file.problem).what}</p>}
    </figure>
  )
}

interface Found {
  /** Null when the file is large and nobody has asked for the search yet. */
  found: boolean | null
  title: string | null
  address: string | null
}

/** An identifier, shown as the name of what it stands for. */
export function ItemLink({ id }: { id: string }) {
  // Asking for one identifier is not asking for the next one shown here.
  return <Identifier key={id} id={id} />
}

function Identifier({ id }: { id: string }) {
  const links = useContext(LinksContext)
  const [asked, setAsked] = useState(false)
  const answer = useAnswer<Found>('lookup', links && { session: links.session, id, asked })
  const item = answer.old ? null : answer.value
  if (links && item?.found && item.address !== null) {
    const address = item.address
    return (
      <span className="item-link">
        <button type="button" className="text-button" title={id} onClick={() => links.showAddress(address)}>
          {item.title ?? id}
        </button>
      </span>
    )
  }
  return (
    <span className="item-link">
      <code>{id}</code>
      {item?.found === null && (
        <button type="button" className="button small" onClick={() => setAsked(true)}>
          Find
        </button>
      )}
      {item?.found === false && <span className="quiet">Not in this file</span>}
    </span>
  )
}

function Address({ text }: { text: string }) {
  return (
    <span className="url">
      <span>{text}</span>
      <CopyButton small text={text} label="Copy link" />
    </span>
  )
}

/** What a link in the file turned out to be. */
interface Target {
  kind: 'web' | 'fragment' | 'text' | 'local'
  url?: string
  id?: string
  library?: string
  path?: string
  problem?: string | null
}

export function FileLink({ href }: { href: string }) {
  const links = useContext(LinksContext)
  const answer = useAnswer<Target>('link', links && { session: links.session, href })
  const target = answer.old ? null : answer.value
  if (target?.kind === 'fragment' && target.id !== undefined) return <ItemLink id={target.id} />
  if (links && target?.kind === 'local' && target.library !== undefined && target.path !== undefined) {
    const { library, path, problem } = target
    if (problem) {
      return (
        <span className="item-link">
          <code>{href}</code>
          <span className="quiet">{failureText(problem).what}</span>
        </span>
      )
    }
    return (
      <span className="item-link">
        <button type="button" className="text-button" title={path} onClick={() => links.showFile(library, path)}>
          {href}
        </button>
      </span>
    )
  }
  return <Address text={href} />
}

/** Identifiers of items in another file, each of which opens that file. */
export function OtherItems(props: { link: CrossLink; ids: { id: string; shown: string }[] }) {
  const links = useContext(LinksContext)
  const { link, ids } = props
  if (!links) return <>{ids.map((i) => i.shown).join(', ')}</>
  return (
    <span className="other-items">
      {ids.map(({ id, shown }) => (
        <button
          key={id}
          type="button"
          className="text-button"
          aria-label={`${shown}: ${link.label}`}
          onClick={() => links.showOther(link, id, shown)}
        >
          {shown}
        </button>
      ))}
      <span className="quiet" aria-hidden>
        {link.label}
      </span>
    </span>
  )
}
