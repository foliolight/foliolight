// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { useCallback, useEffect, useRef, useState } from 'react'
import { asProblem, call } from './api'
import { HashIcon, XIcon } from './icons'
import { CopyButton, IconButton, Status, type Tone } from './parts'
import type { Status as FileStatus } from './types'
import { day, failureText, fileSize } from './words'

interface Compared {
  result: 'match' | 'different' | 'weak' | 'not-a-hash' | 'waiting'
  algorithm?: string
}

function resultText({ result, algorithm }: Compared): [Tone, string] {
  switch (result) {
    case 'match':
      return ['matches', `Match. This file's ${algorithm} matches the hash you pasted.`]
    case 'different':
      return [
        'danger',
        'Does not match. This is not the file the hash was made from. It may be a different version, or it may have been changed. Check with the provider before relying on it.',
      ]
    case 'weak':
      return [
        'warning',
        `This looks like an ${algorithm} hash. Those are too weak to rely on for this check. Ask the provider for SHA-256.`,
      ]
    case 'waiting':
      return ['info', 'The hash of this file is still being worked out.']
    default:
      return ['info', "That doesn't look like a hash."]
  }
}

export function HashBadge(props: {
  status: FileStatus
  open: boolean
  setOpen: (open: boolean) => void
}) {
  const { status, open, setOpen } = props
  const { sha256, session } = status
  const [text, setText] = useState('')
  const [compared, setCompared] = useState<[Tone, string] | null>(null)
  const [listed, setListed] = useState<{ list: string; result: string } | null>(null)
  const button = useRef<HTMLButtonElement>(null)
  const panel = useRef<HTMLDivElement>(null)
  const result = useRef<HTMLDivElement>(null)
  const ending = sha256?.slice(-8)

  const close = useCallback(() => {
    setOpen(false)
    button.current?.focus()
  }, [setOpen])

  useEffect(() => {
    if (!open) return
    panel.current?.querySelector<HTMLElement>('textarea')?.focus()
    const outside = (event: PointerEvent) => {
      const target = event.target as globalThis.Node
      if (!panel.current?.contains(target) && !button.current?.contains(target)) setOpen(false)
    }
    document.addEventListener('pointerdown', outside)
    return () => document.removeEventListener('pointerdown', outside)
  }, [open, setOpen])

  useEffect(() => {
    if (!open || !sha256) return
    let stop = false
    call<{ list: string; result: string } | null>('folderHashes', { session })
      .then((found) => !stop && setListed(found))
      .catch(() => !stop && setListed(null))
    return () => {
      stop = true
    }
  }, [open, session, sha256])

  useEffect(() => {
    if (!text.trim()) {
      setCompared(null)
      return
    }
    let stop = false
    call<Compared>('compareHash', { session, text })
      .then((found) => !stop && setCompared(resultText(found)))
      .catch((error) => !stop && setCompared(['danger', failureText(asProblem(error).code).what]))
    return () => {
      stop = true
    }
  }, [session, sha256, text])

  // On a small window the answer could be below the edge of the panel.
  useEffect(() => {
    if (compared) result.current?.scrollIntoView({ block: 'nearest' })
  }, [compared])

  const state = status.changedOnDisk
    ? 'changed on disk'
    : ending
      ? `ending ${ending.slice(0, 4)} ${ending.slice(4)}`
      : status.finished
        ? 'not known'
        : 'being worked out'
  return (
    <div className="hash">
      <button
        ref={button}
        type="button"
        className="badge-button"
        aria-expanded={open}
        aria-haspopup="dialog"
        aria-label={`Open file ${status.name}, SHA-256 ${state}. Select to check the hash.`}
        title="File identity and hash check (Ctrl+Shift+H)"
        onClick={() => (open ? close() : setOpen(true))}
      >
        <HashIcon aria-hidden />
        <span className="hash-name">SHA-256 </span>
        {ending && !status.changedOnDisk ? <code>{state}</code> : <span>{state}</span>}
      </button>
      {open && (
        // Esc closes the panel from anywhere inside it.
        // eslint-disable-next-line jsx-a11y/no-noninteractive-element-interactions
        <div
          ref={panel}
          className="popover"
          role="dialog"
          tabIndex={-1}
          aria-label="File identity and hash check"
          onKeyDown={(event) => {
            if (event.key !== 'Escape') return
            event.stopPropagation()
            close()
          }}
        >
          <div className="popover-head">
            <h2>{status.name}</h2>
            <IconButton label="Close" onClick={close}>
              <XIcon aria-hidden />
            </IconButton>
          </div>
          <p className="quiet">{status.inArchive ? `${fileSize(status.size)}, in an archive` : `${fileSize(status.size)}, last changed ${day(status.modified)}`}</p>
          {sha256 ? (
            <>
              <p>SHA-256</p>
              <code className="hash-full">{sha256.replaceAll(/(.{8})(?=.)/g, '$1 ')}</code>
              <CopyButton text={sha256} label="Copy full hash" />
            </>
          ) : (
            <p>{status.finished ? 'The hash could not be worked out.' : 'Working out the hash...'}</p>
          )}
          <label htmlFor="pasted-hash">Compare with a hash from the provider</label>
          <textarea
            id="pasted-hash"
            rows={2}
            spellCheck={false}
            placeholder="Paste a hash here"
            value={text}
            onChange={(event) => setText(event.target.value)}
          />
          <div ref={result} aria-live="polite">
            {compared && <Status tone={compared[0]}>{compared[1]}</Status>}
          </div>
          {listed && (
            <>
              <Status tone={listed.result === 'match' ? 'matches' : 'danger'}>
                {listed.result === 'match'
                  ? `Match. ${listed.list} in this folder lists this file with the same hash.`
                  : `Does not match. ${listed.list} in this folder lists this file with a different hash.`}
              </Status>
              <p className="quiet">
                A list in the same folder only shows whether the file changed since the list was
                made. It does not show who made either one.
              </p>
            </>
          )}
        </div>
      )}
    </div>
  )
}
