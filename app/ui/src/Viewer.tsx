// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { useCallback, useEffect, useRef, useState, type RefObject } from 'react'
import { call } from './api'
import { FindBar } from './FindBar'
import { HashBadge } from './HashBadge'
import { CodeIcon, SidebarIcon, TreeStructureIcon } from './icons'
import { Outline } from './outline-model'
import { OutlineView } from './OutlineView'
import { FailurePanel, IconButton, Notice } from './parts'
import { SourceView } from './SourceView'
import type { Hit, Node, Place, Status, Step } from './types'
import type { Opened } from './useSession'
import { fileSize, noticeText } from './words'

export type Tab = 'outline' | 'source'

const TABS: [Tab, string, typeof CodeIcon][] = [
  ['outline', 'Outline', TreeStructureIcon],
  ['source', 'Source', CodeIcon],
]

/** Most files are read before this shows. It also speaks at each quarter. */
function Progress(props: { status: Status; onCancel: () => void }) {
  const [late, setLate] = useState(false)
  useEffect(() => {
    const timer = setTimeout(() => setLate(true), 600)
    return () => clearTimeout(timer)
  }, [])
  const { read, length, size, name } = props.status
  const part = Math.min(1, read / Math.max(1, length ?? size))
  const percent = Math.floor(part * 100)
  if (!late) return null
  return (
    <div className="progress">
      <label htmlFor="reading">{`Reading ${name}`}</label>
      <progress id="reading" max={100} value={percent} />
      <span>{percent}%</span>
      <button type="button" className="button small" onClick={props.onCancel}>
        Cancel
      </button>
      <span className="sr-only" role="status">
        {`${Math.floor(percent / 25) * 25} percent read`}
      </span>
    </div>
  )
}

export function Viewer(props: {
  place: Place
  libraryName: string | null
  opened: Opened
  textScale: number
  tab: Tab
  setTab: (tab: Tab) => void
  hashOpen: boolean
  setHashOpen: (open: boolean) => void
  findRef: RefObject<HTMLInputElement | null>
  goToRef: RefObject<HTMLInputElement | null>
  sourceLine: { line: number; ask: number } | null
  onSourceLine: (line: number) => void
  side: { open: boolean; toggle: () => void }
  onSelect: (address: string, node: Node | null) => void
  onReopen: (download: boolean) => void
}) {
  const { opened, place, tab, setTab } = props
  const { status, problem } = opened
  const session = status?.session ?? null
  const phase = status?.phase
  const readable = !!phase && !['opening', 'failed', 'cancelled'].includes(phase)
  const [outline, setOutline] = useState<Outline | null>(null)
  const [target, setTarget] = useState<Step[] | null>(null)
  // How many notices had been seen when they were dismissed. More can follow.
  const [dismissed, setDismissed] = useState(0)
  const tabs = useRef<HTMLDivElement>(null)

  useEffect(() => {
    if (!readable || session === null) return
    const fresh = new Outline(session)
    setOutline(fresh)
    setTarget(null)
    setDismissed(0)
    // A failure here is also in the status, which has the words for it.
    fresh.start().catch(() => undefined)
    return () => {
      fresh.close()
      setOutline(null)
    }
  }, [readable, session])

  useEffect(() => {
    if (phase === 'ready') outline?.recount().catch(() => undefined)
  }, [outline, phase])

  const { onSourceLine } = props
  // Only the last result asked for is shown, however late the others arrive.
  const lastHit = useRef(0)
  const showHit = useCallback(
    async (hit: Hit) => {
      lastHit.current += 1
      const mine = lastHit.current
      if (tab === 'source') {
        onSourceLine(hit.line)
        return
      }
      const { offset, line } = hit
      const way = await call<Step[]>('locate', { session, offset, line }).catch(() => null)
      if (mine === lastHit.current) setTarget(way)
    },
    [onSourceLine, session, tab],
  )

  const crumbs = [...(props.libraryName ? [props.libraryName] : []), ...place.path.split('/')]
  const name = crumbs.pop() ?? ''
  const failure = status?.failure
  return (
    <>
      <div className="file-head">
        <div className="file-title">
          <p className="crumbs">{crumbs.join(' / ')}</p>
          <h1 title={name}>{name}</h1>
        </div>
        {status && (
          <HashBadge
            key={status.session}
            status={status}
            open={props.hashOpen}
            setOpen={props.setHashOpen}
          />
        )}
        <IconButton label="Details" pressed={props.side.open} onClick={props.side.toggle}>
          <SidebarIcon mirrored aria-hidden />
        </IconButton>
      </div>

      {readable && status && (
        <div className="view-bar">
          <div ref={tabs} className="tabs" role="tablist" aria-label="How to show this file">
            {TABS.map(([id, label, Icon], i) => (
              <button
                key={id}
                id={`tab-${id}`}
                type="button"
                role="tab"
                aria-selected={tab === id}
                aria-controls="view"
                tabIndex={tab === id ? 0 : -1}
                onClick={() => setTab(id)}
                onKeyDown={(event) => {
                  const step = { ArrowRight: 1, ArrowLeft: -1 }[event.key]
                  if (!step) return
                  const next = TABS[(i + step + TABS.length) % TABS.length]?.[0]
                  if (!next) return
                  setTab(next)
                  tabs.current?.querySelector<HTMLElement>(`#tab-${next}`)?.focus()
                }}
              >
                <Icon aria-hidden />
                {label}
              </button>
            ))}
          </div>
          <FindBar
            key={status.session}
            session={status.session}
            disabled={false}
            inputRef={props.findRef}
            onHit={(hit) => void showHit(hit)}
          />
        </div>
      )}

      <div className="notices">
        {status?.changedOnDisk && (
          <Notice
            tone="warning"
            title="This file changed on disk after you opened it"
            actions={
              <button type="button" className="button" onClick={() => props.onReopen(false)}>
                Open the new version
              </button>
            }
          />
        )}
        {problem?.code === 'cloud-only' ? (
          <Notice
            tone="info"
            title="This file is in the cloud"
            actions={
              <button type="button" className="button primary" onClick={() => props.onReopen(true)}>
                Download and open
              </button>
            }
          >
            <p>It is not on this computer yet. Your sync application will download it.</p>
          </Notice>
        ) : (
          problem && (
            <FailurePanel
              title="Cannot open this file"
              code={problem.code}
              detail={problem.detail}
              actions={
                <button type="button" className="button" onClick={() => props.onReopen(false)}>
                  Try again
                </button>
              }
            />
          )
        )}
        {failure && (
          <FailurePanel
            title={
              readable && failure.line
                ? `This file is damaged at line ${failure.line.toLocaleString()}. What comes before it is shown.`
                : 'Cannot read this file'
            }
            code={failure.code}
            detail={failure.detail}
          />
        )}
        {phase === 'cancelled' && (
          <Notice
            tone="info"
            title="Opening was cancelled"
            actions={
              <button type="button" className="button" onClick={() => props.onReopen(false)}>
                Open it again
              </button>
            }
          />
        )}
        {phase === 'partly-read' && (
          <Notice
            tone="info"
            title="Only part of this file was read"
            actions={
              <button type="button" className="button" onClick={() => props.onReopen(false)}>
                Read all of it
              </button>
            }
          >
            <p>You cancelled reading. You can still browse, but some counts are missing.</p>
          </Notice>
        )}
        {readable && status && status.notices.length > dismissed && (
          <Notice tone="info" title="About this file" onDismiss={() => setDismissed(status.notices.length)}>
            {status.notices.slice(0, 5).map((notice, i) => (
              <p key={`${notice.kind}-${i}`}>{noticeText(notice)}</p>
            ))}
            {status.notices.length > 5 && <p>There are more like these.</p>}
          </Notice>
        )}
        {status && (phase === 'indexing' || phase === 'opening') && (
          <Progress
            status={status}
            onCancel={() => void call('cancel', { session }).catch(() => undefined)}
          />
        )}
      </div>

      {readable && status && outline && (
        <div className="view" id="view" role="tabpanel" aria-labelledby={`tab-${tab}`}>
          {tab === 'outline' ? (
            <OutlineView
              key={status.session}
              outline={outline}
              textScale={props.textScale}
              target={target}
              onSelect={props.onSelect}
            />
          ) : (
            <SourceView
              key={status.session}
              status={status}
              textScale={props.textScale}
              target={props.sourceLine}
              goToRef={props.goToRef}
            />
          )}
        </div>
      )}
      {!status && !problem && (
        <p className="empty-note" role="status">
          Opening...
        </p>
      )}
    </>
  )
}

export function statusText(status: Status): string[] {
  const phases: Partial<Record<Status['phase'], string>> = {
    ready: 'Read to the end',
    indexing: 'Reading',
    damaged: 'Damaged',
    'partly-read': 'Partly read',
  }
  const oscal = status.oscal && `OSCAL ${status.oscal.title} ${status.oscal.version}`
  return [status.format, oscal, fileSize(status.size), phases[status.phase]].filter((t) => !!t) as string[]
}
