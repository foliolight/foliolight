// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { asProblem, call, type Problem } from './api'
import { Attachment } from './Attachment'
import type { Building } from './Builder'
import { summary, type ReviewComment, type Spot } from './comment-model'
import { CommentsPanel, FirstNotice } from './CommentsPanel'
import { DetailsPanel } from './DetailsPanel'
import { RecordPanel, type Chosen, type DocumentPlace } from './DocumentView'
import { HelpDialog } from './HelpDialog'
import {
  ArrowLeftIcon,
  ArrowRightIcon,
  BookOpenIcon,
  FolderOpenIcon,
  GearIcon,
  PlusIcon,
  SidebarSimpleIcon,
  XIcon,
} from './icons'
import { LibraryPanel, isDocument } from './LibraryPanel'
import { LinksContext, type Links } from './links'
import type { Pending } from './review-types'
import { ask } from './useAnswer'
import type { CrossLink } from './view-types'
import { PendingNotice, ReviewFiles } from './ReviewFiles'
import { Dialog, FailurePanel, IconButton, Notice } from './parts'
import { SettingsDialog } from './SettingsDialog'
import { UpdateNotices, useUpdates } from './updates'
import type { About, Entry, Node, Place, Settings, Status } from './types'
import { canWrite, useComments } from './useComments'
import { useSession } from './useSession'
import { Viewer, statusText, type Tab } from './Viewer'
import { pixels } from './window'

type Layout = 'three-pane' | 'two-pane' | 'one-pane' | 'stacked'

interface Shown extends Place {
  attachment: boolean
}

interface Sought extends Place {
  id: string
  name: string
  link: CrossLink
  missing: boolean
  /** The file that was open already. */
  same: boolean
}

/** How a file was left, to find it so again on the way back. */
export interface Left extends DocumentPlace {
  tab: Tab
  /** The view chosen for this file only. */
  picked: string | null | undefined
}

/** Which panels fit. The widths follow the text size. */
function useLayout(textScale: number): Layout {
  const [layout, setLayout] = useState<Layout>('three-pane')
  useEffect(() => {
    const measure = () => {
      const width = document.documentElement.clientWidth
      if (width < pixels(38, textScale)) setLayout('stacked')
      else if (width < pixels(47, textScale)) setLayout('one-pane')
      else if (width < pixels(64.5, textScale)) setLayout('two-pane')
      else setLayout('three-pane')
    }
    measure()
    const observer = new ResizeObserver(measure)
    observer.observe(document.documentElement)
    return () => observer.disconnect()
  }, [textScale])
  return layout
}

/** A bar between two panels that can be dragged, or moved with the arrows. */
function Splitter(props: {
  label: string
  width: number
  min: number
  max: number
  /** 1 when the panel is on the left of the bar, -1 when on the right. */
  side: 1 | -1
  onWidth: (width: number) => void
}) {
  const { width, min, max, side, onWidth } = props
  const clamp = (to: number) => onWidth(Math.round(Math.max(min, Math.min(max, to))))
  return (
    // A focusable separator is a control, though the rule does not know it.
    // eslint-disable-next-line jsx-a11y/no-noninteractive-element-interactions
    <div
      className="splitter"
      role="separator"
      aria-orientation="vertical"
      aria-label={props.label}
      aria-valuenow={Math.round(width)}
      aria-valuemin={Math.round(min)}
      aria-valuemax={Math.round(max)}
      // eslint-disable-next-line jsx-a11y/no-noninteractive-tabindex
      tabIndex={0}
      onKeyDown={(event) => {
        const step = { ArrowLeft: -16, ArrowRight: 16 }[event.key]
        if (!step) return
        event.preventDefault()
        clamp(width + step * side)
      }}
      onPointerDown={(event) => {
        event.preventDefault()
        const bar = event.currentTarget
        const from = event.clientX
        bar.setPointerCapture(event.pointerId)
        const move = (e: PointerEvent) => clamp(width + (e.clientX - from) * side)
        bar.addEventListener('pointermove', move)
        bar.addEventListener('lostpointercapture', () => bar.removeEventListener('pointermove', move), {
          once: true,
        })
      }}
    />
  )
}

function OpenDocument(props: {
  place: Shown
  libraryName: string | null
  textScale: number
  tab: Tab
  setTab: (tab: Tab) => void
  side: { fits: boolean; open: boolean; toggle: () => void }
  hashOpen: boolean
  setHashOpen: (open: boolean) => void
  findRef: React.RefObject<HTMLInputElement | null>
  goToRef: React.RefObject<HTMLInputElement | null>
  sourceLine: { line: number; ask: number } | null
  onSourceLine: (line: number) => void
  onStatus: (status: Status | null) => void
  onSelect: (address: string, node: Node | null) => void
  comments: ReviewComment[]
  settings: Settings
  viewsAt: number
  onSetting: (name: string, value: unknown) => void
  chosen: Chosen | null
  onChoose: (chosen: Chosen | null) => void
  outlinePlace: { address: string; ask: number; focus?: boolean } | null
  left: Left | null
  onLeft: (left: Partial<Left>) => void
  onRestore: (chosen: Chosen) => void
  onBound: () => void
  building: Building | null
  onBuilding: (building: Building | null) => void
}) {
  const [asked, setAsked] = useState({ download: false, again: 0 })
  const opened = useSession(props.place, asked.download, asked.again)
  const { onStatus } = props
  useEffect(() => onStatus(opened.status), [onStatus, opened.status])
  return (
    <Viewer
      {...props}
      opened={opened}
      onReopen={(download) => setAsked((a) => ({ download, again: a.again + 1 }))}
    />
  )
}

type SideTab = 'details' | 'comments'

function SideTabs(props: { tab: SideTab; setTab: (tab: SideTab) => void; comments: number }) {
  const { tab, setTab, comments } = props
  const tabs: [SideTab, string][] = [
    ['details', 'Details'],
    ['comments', comments > 0 ? `Comments (${comments.toLocaleString()})` : 'Comments'],
  ]
  const move = (event: React.KeyboardEvent) => {
    if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return
    event.preventDefault()
    const to = tab === 'details' ? 'comments' : 'details'
    setTab(to)
    document.getElementById(`side-tab-${to}`)?.focus()
  }
  return (
    <div className="tabs" role="tablist" tabIndex={-1} aria-label="About this file" onKeyDown={move}>
      {tabs.map(([id, label]) => (
        <button
          key={id}
          id={`side-tab-${id}`}
          type="button"
          role="tab"
          aria-selected={tab === id}
          aria-controls={tab === id ? `side-${id}` : undefined}
          tabIndex={tab === id ? 0 : -1}
          onClick={() => setTab(id)}
        >
          {label}
        </button>
      ))}
    </div>
  )
}

function typing(target: EventTarget | null): boolean {
  return target instanceof HTMLElement && target.matches('input, textarea')
}

export function App() {
  const [about, setAbout] = useState<About | null>(null)
  const [problem, setProblem] = useState<Problem | null>(null)
  const [library, setLibrary] = useState<string | null>(null)
  const [history, setHistory] = useState<{ items: Shown[]; at: number }>({ items: [], at: -1 })
  const [dialog, setDialog] = useState<'settings' | 'help' | null>(null)
  const updates = useUpdates(about?.settings.updates.check ?? false)
  const settingsButton = useRef<HTMLButtonElement>(null)
  const [viewsAt, setViewsAt] = useState(0)
  const [tab, setTab] = useState<Tab>('document')
  const [hashOpen, setHashOpen] = useState(false)
  const [status, setStatus] = useState<Status | null>(null)
  const [selected, setSelected] = useState<{ address: string; node: Node } | null>(null)
  const [chosen, setChosen] = useState<Chosen | null>(null)
  const [outlinePlace, setOutlinePlace] = useState<{ address: string; ask: number; focus?: boolean } | null>(null)
  const [sourceLine, setSourceLine] = useState<{ line: number; ask: number } | null>(null)
  const [panels, setPanels] = useState({ library: true, side: true })
  const [drawer, setDrawer] = useState<'library' | 'side' | null>(null)
  const [widths, setWidths] = useState<{ library?: number; side?: number }>({})
  const [pending, setPending] = useState<{ library: string; found: Pending } | null>(null)
  const [reviewing, setReviewing] = useState(false)
  const [review, setReview] = useState<{ library: string; job: number } | null>(null)
  const [building, setBuilding] = useState<Building | null>(null)
  const [sideTab, setSideTab] = useState<SideTab>('details')
  // Where the record beside the table is. The table itself knows only its row.
  const [recordPlace, setRecordPlace] = useState<{ address: string; title: string } | null | undefined>(null)
  // The record is in a large window, with its comments below it.
  const [large, setLarge] = useState(false)
  // Asked before the first comment, and what that comment will be about.
  const [firstNotice, setFirstNotice] = useState<'selected' | 'whole' | false>(false)
  // An item to go to in a file that is being opened.
  const [sought, setSought] = useState<Sought | null>(null)
  // Goes up when a file asked for by a link is not wanted any more.
  const seeking = useRef(0)
  // What a link led to, for those who hear it.
  const [arrived, setArrived] = useState('')
  const missing = useRef<HTMLDivElement>(null)
  const lefts = useRef(new WeakMap<Shown, Left>())
  const [left, setLeft] = useState<Left | null>(null)
  const now = useRef<Partial<Left>>({})
  // The file opened next is a sample for a new view.
  const buildNext = useRef(false)
  const findRef = useRef<HTMLInputElement>(null)
  const filterRef = useRef<HTMLInputElement>(null)
  const goToRef = useRef<HTMLInputElement>(null)

  const textScale = about?.settings.ui.textScale ?? 100
  const layout = useLayout(textScale)
  const shown = history.items[history.at] ?? null
  const libraries = about?.settings.libraries ?? []
  const current = libraries.find((l) => l.id === library) ?? libraries[0] ?? null
  const mac = about?.platform === 'macos'

  useEffect(() => {
    call<About>('state')
      .then(setAbout)
      .catch((error) => setProblem(asProblem(error)))
  }, [])

  // The theme and text size are attributes that the design tokens react to.
  const ui = about?.settings.ui
  useEffect(() => {
    if (!ui) return
    const { dataset } = document.documentElement
    if (ui.theme === 'system') delete dataset.theme
    else dataset.theme = ui.theme
    dataset.textScale = String(ui.textScale)
    dataset.motion = ui.reduceMotion
  }, [ui])

  const currentId = current?.id ?? null
  const lookedFor = useRef(0)
  const lookForNew = useCallback(async (library: string) => {
    const ask = ++lookedFor.current
    try {
      const found = await call<Pending>('reviewPending', { library })
      // A later look has the newer answer.
      if (ask === lookedFor.current) setPending({ library, found })
      return found
    } catch {
      // The library panel says why the folder cannot be read.
      return null
    }
  }, [])
  useEffect(() => {
    if (currentId) void lookForNew(currentId)
    setReviewing(false)
  }, [currentId, lookForNew])

  // Called before another file is shown.
  const leave = useRef(() => undefined as void)
  useEffect(() => {
    leave.current = () => {
      if (shown) lefts.current.set(shown, { page: undefined, asks: {}, picked: undefined, view: null, ...now.current, tab, chosen })
    }
  })
  const keepPlace = useCallback((left: Partial<Left>) => {
    now.current = { ...now.current, ...left }
  }, [])

  const show = useCallback((place: Shown) => {
    leave.current()
    setReviewing(false)
    setHistory(({ items, at }) => {
      const now = items[at]
      if (now?.library === place.library && now.path === place.path) return { items, at }
      const kept = items.slice(Math.max(0, at - 49), at + 1)
      return { items: [...kept, place], at: kept.length }
    })
    setDrawer(null)
  }, [])

  // A different file starts clean.
  useEffect(() => {
    // Unless it is one to come back to.
    const before = (shown && lefts.current.get(shown)) ?? null
    setLeft(before)
    if (before) setTab(before.tab)
    now.current = {}
    seeking.current += 1
    setArrived('')
    setProblem(null)
    setSelected(null)
    setChosen(null)
    setRecordPlace(null)
    setLarge(false)
    setFirstNotice(false)
    setOutlinePlace(null)
    setSourceLine(null)
    setStatus(null)
    setHashOpen(false)
    setSought((s) => (s && s.library === shown?.library && s.path === shown.path ? s : null))
    setBuilding(buildNext.current ? { from: null, add: false } : null)
    buildNext.current = false
  }, [shown])

  const chooseLibrary = useCallback(async () => {
    try {
      setProblem(null)
      const added = await call<{ library: string; added: boolean } | null>('chooseLibrary')
      if (!added) return
      setAbout(await call<About>('state'))
      setLibrary(added.library)
      // A library just added is reviewed straight away.
      const found = added.added ? await lookForNew(added.library) : null
      if (found && found.systems.length > 0) setReviewing(true)
    } catch (error) {
      setProblem(asProblem(error))
    }
  }, [lookForNew])

  const chooseFile = async () => {
    try {
      setProblem(null)
      const chosen = await call<Place | null>('chooseFile')
      if (chosen) show({ ...chosen, attachment: false })
    } catch (error) {
      setProblem(asProblem(error))
    }
  }

  const go = useCallback((by: number) => {
    leave.current()
    setHistory((h) => ({ ...h, at: Math.max(0, Math.min(h.items.length - 1, h.at + by)) }))
  }, [])

  const showSource = useCallback((line: number) => {
    setTab('source')
    setSourceLine((s) => ({ line, ask: (s?.ask ?? 0) + 1 }))
  }, [])

  const select = useCallback((address: string, node: Node | null) => {
    setSelected(node && { address, node })
    if (!node) return
    setChosen(null)
    setLarge(false)
  }, [])

  const session = status?.session ?? null
  // What a link leads to is behind the large window, so that closes.
  const showAddress = useCallback((address: string) => {
    setLarge(false)
    setTab('outline')
    setOutlinePlace((p) => ({ address, ask: (p?.ask ?? 0) + 1 }))
    setDrawer(null)
  }, [])
  const links = useMemo<Links | null>(
    () =>
      session === null || building
        ? null
        : {
            session,
            showAddress,
            showFile: (library, path) => {
              setLarge(false)
              show({ library, path, attachment: !isDocument(path) })
            },
            showOther: async (link, id, name) => {
              setLarge(false)
              seeking.current += 1
              const mine = seeking.current
              try {
                setProblem(null)
                setArrived('')
                const { documentType, samePeriod, view } = link
                const place = await call<Place>('otherFile', { session, documentType, samePeriod, view })
                // Something else was opened or started while this was looked for.
                if (mine !== seeking.current) return
                const same = shown?.library === place.library && shown.path === place.path
                setSought({ ...place, id, name, link, missing: false, same })
                show({ ...place, attachment: false })
              } catch (error) {
                if (mine === seeking.current) setProblem(asProblem(error))
              }
            },
          },
    [building, session, show, showAddress, shown],
  )
  useEffect(() => {
    if (building) seeking.current += 1
  }, [building])

  const isSoughtHere = !!sought && shown?.library === sought.library && shown.path === sought.path
  const isStatusHere = status?.library === sought?.library && status?.path === sought?.path
  // A file with an end that cannot be read is searched as far as it goes.
  const canSeek = isSoughtHere && !sought.missing && isStatusHere && !!status?.finished
  const isPart = status?.phase !== 'ready'
  useEffect(() => {
    if (!canSeek || session === null) return
    let stop = false
    const { id, link } = sought
    ask<{ address: string | null }>('otherItem', { session, id, idKind: link.idKind, view: link.view })
      .then(({ address }) => {
        if (stop) return
        setSought(address === null ? { ...sought, missing: true } : null)
        if (address === null) return
        setTab('outline')
        setOutlinePlace((p) => ({ address, ask: (p?.ask ?? 0) + 1, focus: true }))
        setArrived(`Opened ${sought.path.split('/').at(-1) ?? ''} at ${sought.name}`)
      })
      .catch((error) => {
        if (stop) return
        setSought(null)
        // The file says itself why it cannot be shown.
        if (status?.failure && status.phase === 'failed') return
        setProblem(asProblem(error))
      })
    return () => {
      stop = true
    }
    // The rest of the status changes nothing once the file has been read.
    // eslint-disable-next-line react/exhaustive-deps
  }, [canSeek, session, sought])
  const isMissing = isSoughtHere && sought.missing
  useEffect(() => {
    if (isMissing) missing.current?.focus()
  }, [isMissing])

  // Another file would throw away the view being made, so there is no way to
  // one until the builder is closed. It also needs the room.
  const busy = building !== null
  const libraryFits = layout === 'three-pane' || layout === 'two-pane'
  const sideFits = layout === 'three-pane' && !busy
  const libraryOpen = !!current && !busy && (libraryFits ? panels.library : drawer === 'library')
  const inReview = reviewing && !!current
  const sideOpen = !inReview && !!shown && !shown.attachment && (sideFits ? panels.side : drawer === 'side')
  const job = review && review.library === currentId ? review.job : null
  const setJob = useCallback(
    (job: number) => currentId && setReview({ library: currentId, job }),
    [currentId],
  )
  const reviewChanged = useCallback(() => {
    if (currentId) void lookForNew(currentId)
  }, [currentId, lookForNew])
  const startReview = () => {
    setReviewing(true)
    setDrawer(null)
  }
  const notice = !inReview && (
    <PendingNotice
      pending={pending && pending.library === currentId ? pending.found : null}
      onReview={startReview}
    />
  )

  const toggle = useCallback(
    (panel: 'library' | 'side') => {
      const fits = panel === 'library' ? libraryFits : sideFits
      if (fits) setPanels((p) => ({ ...p, [panel]: !p[panel] }))
      else setDrawer((d) => (d === panel ? null : panel))
    },
    [libraryFits, sideFits],
  )

  const choose = useCallback(
    (to: Chosen | null) => {
      setChosen(to)
      if (!to) return
      // Someone who reads comments goes on doing so, unless a match is in a
      // field of the record.
      if (!sideOpen || to.field != null) setSideTab('details')
      if (sideFits) setPanels((p) => ({ ...p, side: true }))
      else setDrawer('side')
    },
    [sideFits, sideOpen],
  )

  const saveSetting = useCallback(async (name: string, value: unknown) => {
    setAbout(await call<About>('changeSettings', { [name]: value }))
  }, [])
  const changeSetting = useCallback(async (name: string, value: unknown) => {
    try {
      await saveSetting(name, value)
    } catch (error) {
      setProblem(asProblem(error))
    }
  }, [saveSetting])

  const comments = useComments(status, shown && `${shown.library}/${shown.path}`)
  const spot = useMemo<Spot | null>(() => {
    if (chosen) return recordPlace ? { ...recordPlace, view: chosen.view } : null
    if (!selected?.address) return null
    const { name, step } = selected.node
    const title = name ?? (/^\d+$/.test(step) ? `item ${Number(step) + 1}` : step)
    return { address: selected.address, title, view: null }
  }, [chosen, recordPlace, selected])
  const { answer: commentsAnswer, draft, setDraft, setRefused, session: commentSession } = comments
  const canComment = commentSession !== null && !!commentsAnswer && !busy && !inReview

  const openSession = useRef(commentSession)
  useEffect(() => {
    openSession.current = commentSession
  }, [commentSession])

  const openDraft = useCallback((whole: boolean) => {
    setFirstNotice(false)
    setDraft({
      id: null,
      updated: '',
      spot: whole ? null : spot,
      text: '',
      status: 'open',
      severity: null,
      tags: '',
      problem: null,
    })
  }, [setDraft, spot])
  const startComment = useCallback(async (whole = false) => {
    if (!canComment || commentSession === null) return
    // The large window has the comments of its record already.
    if (!large) {
      setSideTab('comments')
      if (!sideOpen) toggle('side')
    }
    if (draft) return
    const refused = commentsAnswer?.problem ? null : await canWrite(commentSession)
    // Another file was opened while this was tried.
    if (openSession.current !== commentSession) return
    setRefused(refused)
    if (refused || commentsAnswer?.problem) return
    if (commentsAnswer?.noticed) openDraft(whole)
    else setFirstNotice(whole ? 'whole' : 'selected')
  }, [canComment, commentSession, commentsAnswer, draft, large, openDraft, setRefused, sideOpen, toggle])

  useEffect(() => {
    // At once if it is showing, so the next key typed is not lost.
    const focus = (ref: React.RefObject<HTMLInputElement | null>) => {
      const now = () => {
        ref.current?.focus()
        ref.current?.select()
      }
      if (ref.current) now()
      else setTimeout(now)
    }
    const onKey = (event: KeyboardEvent) => {
      const ctrl = event.ctrlKey || event.metaKey
      const key = event.key.toLowerCase()
      // These would load the window again, and lose what is being written.
      if (key === 'f5' || (ctrl && key === 'r')) event.preventDefault()
      // AltGr is Ctrl+Alt too, so not where something is being typed.
      const comment = ctrl && event.altKey && !event.shiftKey && event.code === 'KeyM' && !typing(event.target)
      const dialogs = document.querySelectorAll('dialog[open]').length
      if (dialogs > 0) {
        if (comment && large && dialogs === 1) {
          event.preventDefault()
          void startComment()
        }
        return
      }
      if (busy && key !== 'f6' && key !== 'escape') {
        if (event.altKey && key.startsWith('arrow')) event.preventDefault()
        return
      }
      const is = (k: string, shift = false) => ctrl && !event.altKey && key === k && event.shiftKey === shift
      if (is('o')) void chooseLibrary()
      else if (is('f')) focus(findRef)
      else if (is('f', true)) {
        if (!libraryOpen) toggle('library')
        focus(filterRef)
      } else if (comment) void startComment()
      else if (is('g')) {
        setTab('source')
        focus(goToRef)
      } else if (is('h', true)) setHashOpen((open) => !open)
      else if (event.altKey && !ctrl && event.code === 'Digit1') setTab('document')
      else if (event.altKey && !ctrl && event.code === 'Digit2') setTab('outline')
      else if (event.altKey && !ctrl && event.code === 'Digit3') setTab('source')
      else if (event.altKey && !ctrl && key === 'arrowleft') go(-1)
      else if (event.altKey && !ctrl && key === 'arrowright') go(1)
      else if (key === 'f5') {
        document.querySelector<HTMLElement>('[aria-label^="Refresh library"]')?.click()
      } else if (key === 'f6') {
        const parts = [...document.querySelectorAll<HTMLElement>('[data-part]')]
        const now = parts.findIndex((p) => p.contains(document.activeElement))
        const step = event.shiftKey ? -1 : 1
        const next = parts[(now + step + parts.length) % parts.length]
        const inside = next?.querySelector<HTMLElement>('[role=tree], input, button, [tabindex="0"]')
        ;(inside ?? next)?.focus()
      } else if (key === 'escape' && drawer) setDrawer(null)
      else return
      event.preventDefault()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [busy, chooseLibrary, drawer, go, large, libraryOpen, startComment, toggle])

  const libraryMin = pixels(15, textScale)
  const sideMin = pixels(17.5, textScale)
  const failed = problem && (
    <FailurePanel
      title="That did not work"
      code={problem.code}
      detail={problem.detail}
      onDismiss={about ? () => setProblem(null) : undefined}
    />
  )

  if (!about) return problem ? <main className="welcome">{failed}</main> : null

  const libraryWidth = Math.max(libraryMin, widths.library ?? pixels(19, textScale))
  const sideWidth = Math.max(sideMin, widths.side ?? pixels(20, textScale))
  const enlarged = large && !!chosen && !!status && !busy && !inReview
  const recordSource =
    busy || status?.format === 'XLSX'
      ? null
      : (line: number) => {
          setLarge(false)
          showSource(line)
          setDrawer(null)
        }
  const recordOutline =
    building || session === null
      ? null
      : showAddress
  const commentsPanel = (inLarge: boolean) => (
    <CommentsPanel
      key={status?.session}
      large={inLarge}
      placing={!!chosen && recordPlace === undefined}
      state={comments}
      spot={spot}
      author={about.settings.comments.author}
      authorLocked={about.locked.some((l) => l === 'comments' || l === 'comments.author')}
      loose={!libraries.some((l) => l.id === shown?.library)}
      onStart={(whole) => void startComment(whole)}
      onGo={showAddress}
      onSetting={saveSetting}
      excerpts={about.settings.comments.storeExcerpts}
    />
  )
  return (
    <LinksContext value={links}>
      <div className="shell" data-layout={layout}>
        <header className="toolbar" data-part>
          {current && !busy && (
            <IconButton label="Library" pressed={libraryOpen} onClick={() => toggle('library')}>
              <SidebarSimpleIcon aria-hidden />
            </IconButton>
          )}
          <span className="wordmark">Foliolight</span>
          {current && !busy && (
            <>
              <select
                aria-label="Library"
                value={current.id}
                onChange={(event) => setLibrary(event.target.value)}
              >
                {libraries.map((l) => (
                  <option key={l.id} value={l.id}>
                    {l.name}
                  </option>
                ))}
              </select>
              <IconButton label="Add a library (Ctrl+O)" onClick={() => void chooseLibrary()}>
                <PlusIcon aria-hidden />
              </IconButton>
            </>
          )}
          {history.items.length > 0 && !busy && (
            <>
              <IconButton label="Back" disabled={history.at <= 0} onClick={() => go(-1)}>
                <ArrowLeftIcon aria-hidden />
              </IconButton>
              <IconButton
                label="Forward"
                disabled={history.at >= history.items.length - 1}
                onClick={() => go(1)}
              >
                <ArrowRightIcon aria-hidden />
              </IconButton>
            </>
          )}
          <span className="spacer" />
          <IconButton label="Help and keyboard shortcuts" onClick={() => setDialog('help')}>
            <BookOpenIcon aria-hidden />
          </IconButton>
          <IconButton ref={settingsButton} label="Settings" onClick={() => setDialog('settings')}>
            <GearIcon aria-hidden />
          </IconButton>
        </header>

        <div className="panes">
          {current && libraryOpen && (
            <nav
              className={libraryFits ? 'pane library' : 'pane library drawer'}
              aria-label="Library"
              data-part
              style={{ width: libraryWidth }}
            >
              {!libraryFits && (
                <IconButton label="Close library" onClick={() => setDrawer(null)}>
                  <XIcon aria-hidden />
                </IconButton>
              )}
              <LibraryPanel
                key={current.id}
                library={current.id}
                textScale={textScale}
                platform={about.platform}
                open={shown}
                filterRef={filterRef}
                onOpen={(e: Entry) => show({ library: current.id, path: e.path, attachment: false })}
                onAttachment={(e: Entry) => show({ library: current.id, path: e.path, attachment: true })}
                notice={notice}
                onRefreshed={() => {
                  // A review that is not on screen is out of date now.
                  if (!inReview) setReview(null)
                  reviewChanged()
                }}
              />
              {libraryFits && (
                <Splitter
                  label="Library width"
                  side={1}
                  width={libraryWidth}
                  min={libraryMin}
                  max={libraryMin * 2}
                  onWidth={(width) => setWidths((w) => ({ ...w, library: width }))}
                />
              )}
            </nav>
          )}

          <main className="pane viewer" data-part>
            <p className="sr-only" role="status">
              {canSeek && !isMissing ? `Looking for ${sought.name}...` : arrived}
            </p>
            {problem && (
              <div className="notices" role="alert">
                {failed}
              </div>
            )}
            {!busy && !inReview && (
              <UpdateNotices
                about={about}
                update={updates.update}
                onSetting={async (changes) => {
                  try {
                    setAbout(await call<About>('changeSettings', changes))
                  } catch (error) {
                    setProblem(asProblem(error))
                  }
                }}
              />
            )}
            {isSoughtHere && !inReview && (
              <div ref={missing} className="notices" tabIndex={-1}>
                {sought.missing ? (
                  <Notice
                    tone="warning"
                    title={isPart ? `${sought.name} is not in the part of this file that could be read` : `${sought.name} is not in this file`}
                    actions={
                      <>
                        {!sought.same && (
                          <button type="button" className="button" onClick={() => go(-1)}>
                            Go back
                          </button>
                        )}
                        <button type="button" className="button" onClick={() => setSought(null)}>
                          Stay here
                        </button>
                      </>
                    }
                  >
                    <p>{`You came from "${sought.link.label}". The file is open so that you can look for yourself.`}</p>
                  </Notice>
                ) : (
                  canSeek && <p aria-hidden>{`Looking for ${sought.name}...`}</p>
                )}
              </div>
            )}
            {inReview && (
              <ReviewFiles
                key={current.id}
                library={current.id}
                libraryName={current.name}
                job={job}
                onJob={setJob}
                onChanged={reviewChanged}
                onClose={() => setReviewing(false)}
                onDone={() => {
                  setReview(null)
                  setReviewing(false)
                }}
                onOpen={(path) => {
                  show({ library: current.id, path, attachment: false })
                  setTab('outline')
                }}
                onBuild={(path) => {
                  const place = { library: current.id, path, attachment: false }
                  // Opening the file that is open already changes nothing.
                  if (shown?.library === place.library && shown.path === path) setBuilding({ from: null, add: false })
                  else buildNext.current = true
                  show(place)
                }}
              />
            )}
            {!inReview && shown?.attachment && <Attachment key={`${shown.library}/${shown.path}`} place={shown} />}
            {!inReview && shown && !shown.attachment && (
              <OpenDocument
                onBound={() => {
                  setReview(null)
                  reviewChanged()
                }}
                key={`${shown.library}/${shown.path}`}
                place={shown}
                libraryName={libraries.find((l) => l.id === shown.library)?.name ?? null}
                textScale={textScale}
                tab={tab}
                setTab={setTab}
                side={{ fits: sideFits, open: sideOpen, toggle: () => toggle('side') }}
                hashOpen={hashOpen}
                setHashOpen={setHashOpen}
                findRef={findRef}
                goToRef={goToRef}
                sourceLine={sourceLine}
                onSourceLine={showSource}
                onStatus={setStatus}
                onSelect={select}
                comments={comments.comments}
                settings={about.settings}
                viewsAt={viewsAt}
              onSetting={changeSetting}
                chosen={chosen}
                onChoose={choose}
                outlinePlace={outlinePlace}
                left={left}
                onLeft={keepPlace}
                onRestore={setChosen}
                building={building}
                onBuilding={setBuilding}
              />
            )}
            {!inReview && !shown && (
              <div className="welcome">
                <FolderOpenIcon aria-hidden />
                {current ? (
                  <>
                    <h1>Choose a file to read</h1>
                    <p>Open a system on the left, then choose one of its files.</p>
                    {!libraryOpen && notice}
                    {!libraryOpen && (
                      <button type="button" className="button primary" onClick={() => toggle('library')}>
                        Show the library
                      </button>
                    )}
                  </>
                ) : (
                  <>
                    <h1>Choose a folder to start</h1>
                    <p>
                      Pick the folder that holds your security packages, with one folder inside it for
                      each system. Foliolight only reads your files. It never changes them.
                    </p>
                    <button
                      type="button"
                      className="button primary"
                      onClick={() => void chooseLibrary()}
                    >
                      Choose a folder...
                    </button>
                  </>
                )}
                <button type="button" className="button" onClick={() => void chooseFile()}>
                  Open a single file...
                </button>
              </div>
            )}
          </main>

          {sideOpen && (
            <aside
              className={sideFits ? 'pane side' : 'pane side drawer'}
              aria-label="Details and comments"
              data-part
              style={{ width: sideWidth }}
            >
              {sideFits && (
                <Splitter
                  label="Width of details and comments"
                  side={-1}
                  width={sideWidth}
                  min={sideMin}
                  max={sideMin * 2}
                  onWidth={(width) => setWidths((w) => ({ ...w, side: width }))}
                />
              )}
              <div className="panel-head">
                <h2 className={busy ? undefined : 'sr-only'}>{busy ? 'Details' : 'Details and comments'}</h2>
                {!busy && <SideTabs tab={sideTab} setTab={setSideTab} comments={comments.comments.length} />}
                <span className="spacer" />
                <IconButton label="Close details and comments" onClick={() => toggle('side')}>
                  <XIcon aria-hidden />
                </IconButton>
              </div>
              {/* Kept while hidden, since it knows where the record is. */}
              <div
                className="side-panel"
                id="side-details"
                role={busy ? undefined : 'tabpanel'}
                aria-labelledby={busy ? undefined : 'side-tab-details'}
                hidden={!busy && sideTab !== 'details'}
              >
              {chosen && status ? (
                <RecordPanel
                  onPlace={setRecordPlace}
                  session={status.session}
                  chosen={chosen}
                  onShowSource={recordSource}
                  onShowOutline={recordOutline}
                  onEnlarge={busy ? null : () => setLarge(true)}
                />
              ) : (
                <DetailsPanel
                  session={status?.session ?? null}
                  selected={selected}
                  onShowSource={
                    status?.format === 'XLSX'
                      ? null
                      : (line) => {
                          showSource(line)
                          setDrawer(null)
                        }
                  }
                />
              )}
              </div>
              {!busy && sideTab === 'comments' && (
                <div className="side-panel" id="side-comments" role="tabpanel" aria-labelledby="side-tab-comments">
                  {/* What is being written is in one place only. */}
                  {!enlarged && commentsPanel(false)}
                </div>
              )}
            </aside>
          )}
        </div>

        <footer className="statusbar" data-part tabIndex={-1}>
          {shown && !shown.attachment && status
            ? statusText(status).map((text) => <span key={text}>{text}</span>)
            : <span>Ready</span>}
          {shown && !shown.attachment && comments.comments.length > 0 && <span>{summary(comments.comments)}</span>}
          <span className="spacer" />
          {!about.settingsSaved && <span>Settings are not being saved</span>}
        </footer>

        {dialog === 'settings' && (
          <SettingsDialog
            about={about}
            updates={updates}
            onChange={setAbout}
            onClose={() => {
              setDialog(null)
              setViewsAt((n) => n + 1)
              // The button is only remembered while no other window was open.
              requestAnimationFrame(() => {
                if (document.activeElement === document.body) settingsButton.current?.focus()
              })
            }}
          />
        )}
        {enlarged && chosen && status && (
          <Dialog
            large
            title={recordPlace?.title ?? 'Record'}
            onClose={() => {
              setLarge(false)
              if (!comments.moving) return
              // A comment waits for its new place, which is chosen beside the comments.
              setSideTab('comments')
              requestAnimationFrame(() => document.getElementById('side-tab-comments')?.focus())
            }}
          >
            <section className="record-part" aria-label="Record">
              <RecordPanel
                large
                session={status.session}
                chosen={chosen}
                onShowSource={recordSource}
                onShowOutline={recordOutline}
              />
            </section>
            <section className="record-part record-comments" aria-label="Comments">
              {commentsPanel(true)}
            </section>
          </Dialog>
        )}
        {firstNotice && commentsAnswer && (
          <FirstNotice
            synced={commentsAnswer.synced}
            onClose={() => setFirstNotice(false)}
            onContinue={() => {
              const { noticed } = about.settings.comments
              void changeSetting('comments.noticed', [...noticed, commentsAnswer.notice]).then(comments.reload)
              openDraft(firstNotice === 'whole')
            }}
          />
        )}
        {dialog === 'help' && <HelpDialog mac={mac} onClose={() => setDialog(null)} />}
      </div>
    </LinksContext>
  )
}
