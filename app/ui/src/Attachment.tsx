// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { useEffect, useRef, useState } from 'react'
import { asProblem, call, type Problem } from './api'
import { ArrowSquareOutIcon } from './icons'
import { isMarkdown, isPicture } from './LibraryPanel'
import { Markdown } from './Markdown'
import { Dialog, FailurePanel, Notice } from './parts'
import type { Picture, Place } from './types'
import { fileSize } from './words'

/** A file beside the documents: a picture, a text in Markdown, or a way to open it. */
export function Attachment({ place }: { place: Place }) {
  const { library, path } = place
  const name = path.split('/').at(-1) ?? path
  const showable = isPicture(name)
  const written = isMarkdown(name)
  // Another application cannot reach into an archive.
  const [packed, setPacked] = useState<boolean | null>(null)
  const [picture, setPicture] = useState<Picture | null>(null)
  const [text, setText] = useState<{ text: string; shortened: boolean } | null>(null)
  const [problem, setProblem] = useState<Problem | null>(null)
  const [ask, setAsk] = useState<{ ask: string; extension: string; path: string } | null>(null)
  const [opened, setOpened] = useState(false)
  // Another file may be showing by the time an answer comes.
  const gone = useRef(false)

  useEffect(() => {
    gone.current = false
    return () => {
      gone.current = true
    }
  }, [])

  useEffect(() => {
    let stop = false
    call<boolean>('inArchive', { library, path })
      .then((found) => !stop && setPacked(found))
      .catch((error) => !stop && setProblem(asProblem(error)))
    return () => {
      stop = true
    }
  }, [library, path])

  useEffect(() => {
    if (!showable) return
    let stop = false
    call<Picture>('image', { library, path })
      .then((found) => !stop && setPicture(found))
      .catch((error) => !stop && setProblem(asProblem(error)))
    return () => {
      stop = true
    }
  }, [library, path, showable])

  useEffect(() => {
    if (!written) return
    let stop = false
    call<{ text: string; shortened: boolean }>('markdown', { library, path })
      .then((found) => !stop && setText(found))
      .catch((error) => !stop && setProblem(asProblem(error)))
    return () => {
      stop = true
    }
  }, [library, path, written])

  const open = async (confirmed: boolean) => {
    setAsk(null)
    try {
      const answer = await call<{ opened?: boolean; ask?: string; extension?: string; path?: string }>(
        'openOutside',
        { library, path, confirmed },
      )
      if (gone.current) return
      if (answer.opened) setOpened(true)
      else {
        const { ask = '', extension = '', path: full = path } = answer
        setAsk({ ask, extension, path: full })
      }
    } catch (error) {
      if (!gone.current) setProblem(asProblem(error))
    }
  }

  const button = packed === false && (
    <button type="button" className="button" onClick={() => void open(false)}>
      <ArrowSquareOutIcon aria-hidden />
      Open in another application
    </button>
  )
  return (
    <>
      <div className="file-head">
        <div className="file-title">
          <p className="crumbs">{path.split('/').slice(0, -1).join(' / ')}</p>
          <h1 title={name}>{name}</h1>
        </div>
      </div>
      <div className="notices">
        {problem && (
          <FailurePanel title="Cannot show this file" code={problem.code} detail={problem.detail} actions={button} />
        )}
        {!showable && !written && (
          <Notice tone="info" title="Foliolight does not show this kind of file" actions={button}>
            {packed ? (
              <p>It is inside an archive. Extract the archive first, then open the file from the folder.</p>
            ) : (
              <p>You can open it in the application your computer uses for it.</p>
            )}
          </Notice>
        )}
        <p role="status" className="quiet">
          {opened ? 'Opened in another application.' : ''}
        </p>
      </div>
      {text && (
        // The region scrolls, so it must be reachable with the keyboard.
        // eslint-disable-next-line jsx-a11y/no-noninteractive-tabindex
        <section className="written" aria-label={`Text of ${name}`} tabIndex={0}>
          {text.shortened && <p className="quiet">The file is long, so only its start is shown.</p>}
          <Markdown headings text={text.text} />
          {button}
        </section>
      )}
      {picture && (
        <figure className="picture">
          <img src={`data:${picture.type};base64,${picture.data}`} alt={name} />
          <figcaption>
            {picture.width !== null && picture.height !== null
              ? `${picture.width} by ${picture.height} pixels, ${fileSize(picture.bytes)}`
              : fileSize(picture.bytes)}
          </figcaption>
          {button}
        </figure>
      )}
      {ask && (
        <Dialog
          title={`Open ${name}?`}
          onClose={() => setAsk(null)}
          footer={
            <>
              <button type="button" className="button" onClick={() => setAsk(null)}>
                Cancel
              </button>
              <button type="button" className="button primary" onClick={() => void open(true)}>
                Open it
              </button>
            </>
          }
        >
          <p>
            {ask.ask === 'unknown-type'
              ? 'Foliolight does not know this kind of file. Only open it if you trust where it came from.'
              : 'This opens the file in another application, outside Foliolight. Only open it if you trust where it came from.'}
          </p>
          <p>{ask.extension ? `Type: .${ask.extension}` : 'This file has no type in its name.'}</p>
          <p className="path">{ask.path}</p>
          {ask.ask === 'first-time' && (
            <p className="quiet">{`You will not be asked again for .${ask.extension} files until you close Foliolight.`}</p>
          )}
        </Dialog>
      )}
    </>
  )
}
