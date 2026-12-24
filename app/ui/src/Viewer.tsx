// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { useCallback, useEffect, useRef, useState, type RefObject } from 'react'
import { asProblem, call, type Problem } from './api'
import { Builder, type Building } from './Builder'
import type { Left } from './App'
import type { ReviewComment } from './comment-model'
import { Compare } from './Compare'
import { DocumentView, type Chosen } from './DocumentView'
import { FindBar } from './FindBar'
import { HashBadge } from './HashBadge'
import { ArticleIcon, CodeIcon, SidebarIcon, TreeStructureIcon } from './icons'
import { Outline } from './outline-model'
import { OutlineView } from './OutlineView'
import { FailurePanel, IconButton, Notice } from './parts'
import { SourceView } from './SourceView'
import type { Hit, Node, Place, Settings, Status, Step } from './types'
import { useAnswer } from './useAnswer'
import type { Seek } from './useSeek'
import type { Opened } from './useSession'
import type { ViewAnswer, ViewsAnswer } from './view-types'
import { FitNotice, ProvidedNotice, StructureCheck, Suggestion, ViewSelect } from './ViewChoice'
import { fileSize, noticeText } from './words'

export type Tab = 'document' | 'outline' | 'source'

const TABS: [Tab, string, typeof CodeIcon][] = [
  ['document', 'Document', ArticleIcon],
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

/** The link or button that led to the outline is gone, and the keyboard needs a place. */
const focusOutline = () =>
  requestAnimationFrame(() => document.querySelector<HTMLElement>('.outline [role=tree]')?.focus())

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
  side: { fits: boolean; open: boolean; toggle: () => void }
  onSelect: (address: string, node: Node | null) => void
  comments: ReviewComment[]
  onReopen: (download: boolean) => void
  settings: Settings
  /** Goes up when views may have been added or removed. */
  viewsAt: number
  onSetting: (name: string, value: unknown) => void
  chosen: Chosen | null
  onChoose: (chosen: Chosen | null) => void
  /** A place to show in the outline. */
  outlinePlace: { address: string; ask: number; focus?: boolean } | null
  /** How the file was left, when someone comes back to it. */
  left: Left | null
  onLeft: (left: Partial<Left>) => void
  onRestore: (chosen: Chosen) => void
  /** A view was saved for this folder, or forgotten. */
  onBound: () => void
  /** A view is being made or changed with this file as the sample. */
  building: Building | null
  onBuilding: (building: Building | null) => void
}) {
  const { opened, place, setTab, settings, viewsAt } = props
  const { status, problem } = opened
  const session = status?.session ?? null
  const phase = status?.phase
  const readable = !!phase && !['opening', 'failed', 'cancelled'].includes(phase)
  const [outline, setOutline] = useState<Outline | null>(null)
  const [target, setTarget] = useState<Step[] | null>(null)
  // How many notices had been seen when they were dismissed. More can follow.
  const [dismissed, setDismissed] = useState(0)
  const tabs = useRef<HTMLDivElement>(null)
  // Asked again after a folder starts or stops using a view.
  const [again, setAgain] = useState(0)
  // A view chosen for this file only. Undefined leaves it to the folder.
  const [picked, setPicked] = useState<string | null | undefined>(undefined)
  const { left, onLeft } = props
  const back = useRef(left)
  useEffect(() => {
    back.current = left
    if (left) setPicked(left.picked)
  }, [left])
  useEffect(() => onLeft({ picked }), [onLeft, picked])
  const [later, setLater] = useState<string[]>([])
  const [bindProblem, setBindProblem] = useState<Problem | null>(null)
  // An answer about another file is no answer about this one.
  const views = useAnswer<ViewsAnswer>(
    'views',
    readable && session !== null ? { session, again, viewsAt } : null,
    session,
  )
  const bound = views.value?.bound ?? null
  const provided = views.value?.provided ?? null
  const plain = views.value?.plain ?? null
  const usual = bound?.installed ? bound.view : plain
  const wanted = picked === undefined ? usual : picked
  const answer = useAnswer<ViewAnswer>(
    'view',
    readable && session !== null && wanted ? { session, view: wanted, again, viewsAt } : null,
  )
  const view = wanted && answer.value?.about.id === wanted ? answer.value : null
  // Without a view to ask for, what was last said about one no longer matters.
  const viewProblem = wanted ? answer.problem : null

  // A view from a package can go away: its pack was installed, changed or
  // removed. Then the installed one takes its place, or the folder's choice.
  useEffect(() => {
    if (!picked?.startsWith('provider:') || !views.value || views.old) return
    if (views.value.provided?.views?.some((v) => v.id === picked)) return
    const installed = picked.slice(picked.indexOf(':', 'provider:'.length) + 1)
    setPicked(views.value.all.some((v) => v.id === installed) ? installed : undefined)
  }, [picked, views.value, views.old])
  // A folder's view that does not fit is not forced on a file.
  const misfit = picked === undefined && view?.fit.outcome === 'does-not-fit' ? view : null
  const active = misfit ? null : view
  const settling = !views.problem && (!views.value || (!!wanted && !view && !viewProblem))
  // The plain table and a view from the package cannot be changed, only replaced.
  const theirs = active?.about.id.startsWith('provider:') ?? false
  const changeable = active && active.about.id !== plain && !theirs ? active.about.id : null
  // A workbook is not text, so it has no source to show.
  const hasSource = status?.format !== 'XLSX'
  const hasDocument = !!active || settling
  const isShown = (id: Tab) => (id === 'document' ? hasDocument : id !== 'source' || hasSource)
  const tab = isShown(props.tab) ? props.tab : hasDocument ? 'document' : 'outline'
  const shownTabs = TABS.filter(([id]) => isShown(id))

  useEffect(() => {
    if (!readable || session === null) return
    const fresh = new Outline(session)
    setOutline(fresh)
    setTarget(null)
    setDismissed(0)
    setPicked(back.current?.picked)
    setLater([])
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
  const [seek, setSeek] = useState<Seek | null>(null)
  // A result is for the view it was asked in, and for as long as that shows.
  const seekIn = tab === 'document' && !props.building ? (active?.about.id ?? null) : null
  useEffect(
    () => () => {
      if (seekIn) setSeek(null)
    },
    [seekIn, session],
  )
  const showHit = useCallback(
    async (hit: Hit, text: string) => {
      lastHit.current += 1
      const mine = lastHit.current
      if (tab === 'source') {
        onSourceLine(hit.line)
        return
      }
      // The outline keeps the place too, for whoever goes there next.
      if (tab === 'document') setSeek({ hit, text, ask: mine, in: `${session} ${seekIn}` })
      const { offset, line } = hit
      const way = await call<Step[]>('locate', { session, offset, line }).catch(() => null)
      if (mine === lastHit.current) setTarget(way)
    },
    [onSourceLine, seekIn, session, tab],
  )

  const { outlinePlace } = props
  useEffect(() => {
    if (!outlinePlace) return
    lastHit.current += 1
    const mine = lastHit.current
    call<Step[]>('find', { session, address: outlinePlace.address })
      .then((way) => {
        if (mine !== lastHit.current) return
        setTarget(way)
        // The link that led here is gone, and the keyboard needs a place.
        if (outlinePlace.focus) {
          focusOutline()
        }
      })
      .catch(() => undefined)
  }, [outlinePlace, session])

  const choose = (to: string | null) => {
    setPicked(to)
    props.onChoose(null)
    setTab(to ? 'document' : 'outline')
  }
  const bind = async (to: string | null) => {
    setBindProblem(null)
    try {
      await call('bindView', { session, view: to })
      props.onBound()
      // Stopping keeps the view on screen for now.
      setPicked(to ?? wanted)
      setAgain((n) => n + 1)
      setTab('document')
    } catch (error) {
      setBindProblem(asProblem(error))
    }
  }
  const notNow = (what: string) => setLater((l) => [...l, what])
  const format = views.value?.check
  const { dismissedFields } = settings.openChecks
  const build = (from: string | null, add = false) => {
    props.onChoose(null)
    props.onBuilding({ from, add })
  }
  // Focus goes to the tab of what shows, once that is known.
  const [returning, setReturning] = useState<{ view: string | null } | null>(null)
  const arrived =
    !settling && (!returning?.view || active?.about.id === returning.view || !!bindProblem || !!answer.problem)
  useEffect(() => {
    if (!returning || props.building || !arrived) return
    setReturning(null)
    tabs.current?.querySelector<HTMLElement>('[aria-selected=true]')?.focus()
  }, [arrived, props.building, returning])
  const canBuild = !!status?.finished && !!views.value
  const built = (view: string | null) => {
    props.onChoose(null)
    props.onBuilding(null)
    setReturning({ view })
  }

  // Kept while its records are looked up in the outline.
  const [comparing, setComparing] = useState<'no' | 'shown' | 'aside'>('no')
  const [compareLeft, setCompareLeft] = useState(false)
  const compareButton = useRef<HTMLButtonElement>(null)
  useEffect(() => setComparing('no'), [session])
  useEffect(() => {
    if (!compareLeft || comparing !== 'no') return
    setCompareLeft(false)
    compareButton.current?.focus()
  }, [compareLeft, comparing])
  const showInOutline = (address: string) => {
    lastHit.current += 1
    const mine = lastHit.current
    setComparing('aside')
    setTab('outline')
    call<Step[]>('find', { session, address })
      .then((way) => mine === lastHit.current && setTarget(way))
      .catch(() => undefined)
  }

  const crumbs = [...(props.libraryName ? [props.libraryName] : []), ...place.path.split('/')]
  const name = crumbs.pop() ?? ''
  const failure = status?.failure
  const isBuilding = props.building !== null && readable
  const isComparing = comparing === 'shown' && readable && !isBuilding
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
        <IconButton label="Details and comments" pressed={props.side.open} onClick={props.side.toggle}>
          <SidebarIcon mirrored aria-hidden />
        </IconButton>
      </div>

      {props.building && canBuild && session !== null && views.value && (
        <Builder
          session={session}
          start={props.building}
          views={views.value}
          textScale={props.textScale}
          settings={settings}
          onSetting={props.onSetting}
          chosen={props.chosen}
          onChoose={props.onChoose}
          onClose={() => built(null)}
          onSaved={(saved, forFolder) => {
            built(saved)
            setAgain((n) => n + 1)
            if (forFolder) void bind(saved)
            else choose(saved)
          }}
        />
      )}

      {readable && !isBuilding && !isComparing && status && (
        <div className="view-bar">
          <div ref={tabs} className="tabs" role="tablist" aria-label="How to show this file">
            {shownTabs.map(([id, label, Icon], i) => (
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
                  const next = shownTabs[(i + step + shownTabs.length) % shownTabs.length]?.[0]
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
            onHit={(hit, text) => void showHit(hit, text)}
          />
        </div>
      )}
      {readable && !isBuilding && !isComparing && session !== null && views.value && (
        <div className="view-tools">
          <ViewSelect
            views={views.value}
            active={active?.about.id ?? null}
            unsigned={theirs && active?.about.trust === 'unsigned'}
            onChoose={choose}
            onBind={(v) => void bind(v)}
            onBuild={canBuild ? () => build(changeable) : null}
          />
          {format && status?.finished && (
            <StructureCheck
              key={`${session} ${format}`}
              session={session}
              format={format}
              auto={settings.openChecks.structureCheck}
              onLine={onSourceLine}
            />
          )}
          {status?.finished && !settling && (
            <button
              ref={compareButton}
              type="button"
              className="button small"
              onClick={() => {
                props.onChoose(null)
                setComparing('shown')
              }}
            >
              {comparing === 'aside' ? 'Back to the comparison' : 'Compare...'}
            </button>
          )}
        </div>
      )}

      {comparing !== 'no' && readable && !isBuilding && status && !settling && (
        <div className="keep" hidden={!isComparing}>
          <Compare
            key={status.session}
            place={place}
            status={status}
            view={active}
            plain={plain}
            shown={isComparing}
            onOutline={showInOutline}
            onClose={() => {
              setComparing('no')
              setCompareLeft(true)
            }}
          />
        </div>
      )}

      <div className="notices" hidden={(isBuilding && canBuild) || isComparing} aria-live="polite" aria-relevant="additions">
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
        {readable &&
          provided &&
          !later.includes('provided') &&
          (provided.refused !== undefined || (!bound && picked === undefined)) && (
            <ProvidedNotice provided={provided} onUse={choose} onDismiss={() => notNow('provided')} />
          )}
        {readable && views.value && (!wanted || wanted === plain) && picked === undefined && !later.includes('suggestion') && (
          <Suggestion
            views={views.value}
            onUse={(v, forFolder) => (forFolder ? void bind(v) : choose(v))}
            onBuild={canBuild ? () => build(null) : null}
            onDismiss={() => notNow('suggestion')}
          />
        )}
        {canBuild &&
          !bound &&
          !plain &&
          picked === undefined &&
          views.value?.matching.length === 0 &&
          !provided?.views &&
          !later.includes('build') && (
            <Notice
              tone="neutral"
              title="No view is made for this kind of file"
              onDismiss={() => notNow('build')}
              actions={
                <button type="button" className="button" onClick={() => build(null)}>
                  Build a view
                </button>
              }
            >
              <p>Outline shows everything in it. A view can show it as tables, text and charts.</p>
            </Notice>
          )}
        {bound && !bound.installed && picked === undefined && (
          <Notice tone="warning" title="The view this folder uses is not on this computer">
            <p>{`It is called ${bound.view}. Choose another view, or use Outline.`}</p>
          </Notice>
        )}
        {misfit && (
          <Notice
            tone="warning"
            title={`${misfit.about.name} does not fit this file`}
            actions={
              <>
                {views.value?.all
                  .filter((v) => views.value?.matching.includes(v.id) && v.id !== misfit.about.id)
                  .slice(0, 3)
                  .map((v) => (
                    <button key={v.id} type="button" className="button" onClick={() => choose(v.id)}>
                      Use {v.name}
                    </button>
                  ))}
                <button type="button" className="button" onClick={() => choose(misfit.about.id)}>
                  Show it anyway
                </button>
                {canBuild && (
                  <button type="button" className="button" onClick={() => build(null)}>
                    Build a view for this file
                  </button>
                )}
              </>
            }
          >
            <p>{`This folder uses that view, but the file has no ${misfit.fit.missing.join(', ')}. Outline shows everything in the file.`}</p>
          </Notice>
        )}
        {active && tab === 'document' && active.fit.outcome === 'does-not-fit' && !later.includes('misfit') && (
          <Notice tone="warning" title="This view does not fit this file" onDismiss={() => notNow('misfit')}>
            <p>{`The file has no ${active.fit.missing.join(', ')}, so parts of this view are empty.`}</p>
          </Notice>
        )}
        {active && tab === 'document' && settings.openChecks.fitNotices && !later.includes('fit') && (
          <FitNotice
            name={active.about.name}
            fit={active.fit}
            dismissed={dismissedFields
              .filter((d) => d.startsWith(`${active.about.id}#`))
              .map((d) => d.slice(active.about.id.length + 1))}
            onAdd={canBuild && changeable ? () => build(changeable, true) : null}
            onLater={() => notNow('fit')}
            // A view from a package lasts as long as its pack, so nothing is
            // kept about it.
            onNever={
              theirs
                ? null
                : () =>
                    props.onSetting('openChecks.dismissedFields', [
                      ...new Set([...dismissedFields, ...active.fit.new.map((f) => `${active.about.id}#${f.name}`)]),
                    ])
            }
          />
        )}
        {(bindProblem ?? viewProblem) && (
          <FailurePanel
            title={bindProblem ? 'Could not save this choice' : 'Cannot use this view'}
            code={(bindProblem ?? viewProblem)?.code ?? ''}
            detail={(bindProblem ?? viewProblem)?.detail}
          />
        )}
        {status && (phase === 'indexing' || phase === 'opening') && (
          <Progress
            status={status}
            onCancel={() => void call('cancel', { session }).catch(() => undefined)}
          />
        )}
      </div>

      {readable && !isBuilding && status && outline && (
        <div className="view" id="view" role="tabpanel" hidden={isComparing} aria-labelledby={`tab-${tab}`}>
          {/* Kept while hidden, so a search or an open page is still there. */}
          {active && (
            <div className="keep" hidden={tab !== 'document'}>
            <DocumentView
              key={`${status.session} ${active.about.id}`}
              session={status.session}
              view={active}
              textScale={props.textScale}
              asTables={settings.ui.chartsAsTables}
              exports={settings.export}
              onAsTables={(on) => props.onSetting('ui.chartsAsTables', on)}
              chosen={props.chosen}
              onChoose={props.onChoose}
              left={left?.view === active.about.id ? left : null}
              onLeft={onLeft}
              onRestore={props.onRestore}
              seek={seek?.in === `${status.session} ${active.about.id}` ? seek : null}
              onShowOutline={() => {
                setTab('outline')
                focusOutline()
              }}
              detailsFit={props.side.fits}
            />
            </div>
          )}
          {tab === 'outline' && (
            <OutlineView
              key={status.session}
              outline={outline}
              textScale={props.textScale}
              target={target}
              onSelect={props.onSelect}
              comments={props.comments}
            />
          )}
          {tab === 'source' && (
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
