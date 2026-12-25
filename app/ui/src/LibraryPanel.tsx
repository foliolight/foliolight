// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode, type Ref } from 'react'
import { asProblem, call, type Problem } from './api'
import {
  ArrowClockwiseIcon,
  BuildingsIcon,
  CloudIcon,
  DotsThreeIcon,
  FileArchiveIcon,
  FileCsvIcon,
  FileIcon,
  FileTextIcon,
  FolderIcon,
  ImageIcon,
  LinkBreakIcon,
  ProhibitIcon,
  PushPinIcon,
} from './icons'
import { FailurePanel, IconButton, Menu, Status, type MenuItem } from './parts'
import { Tree, type TreeRow } from './Tree'
import type { Entry, Listing, Place } from './types'
import { count, day, entryName, failureText, fileSize, orderText } from './words'

/** Folders looked through when filtering. */
const MOST_FOLDERS = 2000

interface Row {
  entry: Entry
  level: number
  position: number
  siblings: number
}

const isFolder = (entry: Entry) => ['system', 'folder', 'archive'].includes(entry.kind)

const PICTURE = /\.(png|jpe?g|gif|webp|svg|bmp)$/i
export const isPicture = (name: string) => PICTURE.test(name)
export const isMarkdown = (name: string) => /\.(md|markdown)$/i.test(name)
/** A file Foliolight reads as a document. */
export const isDocument = (name: string) => /\.((json|xml|ya?ml|[ct]sv)(\.gz)?|sarif|xls[xm])$/i.test(name)

function EntryIcon({ entry }: { entry: Entry }) {
  if (entry.kind === 'system') return <BuildingsIcon aria-hidden />
  if (entry.kind === 'folder') return <FolderIcon aria-hidden />
  if (entry.kind === 'archive') return <FileArchiveIcon aria-hidden />
  if (entry.kind === 'link') return <LinkBreakIcon aria-hidden />
  if (entry.cloudOnly) return <CloudIcon aria-hidden />
  if (entry.tooLarge) return <ProhibitIcon aria-hidden />
  if (isPicture(entry.name)) return <ImageIcon aria-hidden />
  if (entry.kind === 'attachment') return <FileIcon aria-hidden />
  if (/\.[ct]sv$/i.test(entry.name)) return <FileCsvIcon aria-hidden />
  return <FileTextIcon aria-hidden />
}

/** The size of a file and its date. A file in an archive has no date worth showing. */
function about(entry: Entry): string {
  const size = fileSize(entry.size)
  return entry.inArchive ? size : `${size}, ${day(entry.version?.date ?? entry.modified)}`
}

/** A provider's views, or a folder among them. */
function ofViews(entry: Entry): boolean {
  return entry.kind === 'folder' && entry.path.toLowerCase().split('/').includes('foliolight-views')
}

/** One line about the selected row. */
function footText(entry: Entry): string {
  if (entry.kind === 'archive') return `Archive, ${about(entry)}`
  if (!isFolder(entry)) return about(entry)
  if (ofViews(entry)) return "Provider's views"
  if (entry.typeLabel) return entry.typeLabel
  if (entry.kind === 'system') return 'System folder'
  return entry.inArchive ? 'Folder in an archive' : 'Folder of a type Foliolight does not know'
}

function EntryRow({ entry }: { entry: Entry }) {
  const { version } = entry
  const notes: string[] = []
  if (entry.kind === 'link') notes.push('Link, not followed')
  else if (entry.cloudOnly) notes.push('In the cloud')
  else if (entry.tooLarge) notes.push('Over the size limit')
  // A provider's views are not a type of document.
  else if (ofViews(entry)) notes.push("Provider's views")
  else if (entry.kind === 'folder' && !entry.type && !entry.inArchive) notes.push('Type not known')
  else if (entry.kind === 'folder' && entry.typeLabel && entry.type !== entry.name) {
    notes.push(entry.type ?? '')
  }
  const details =
    isFolder(entry) && entry.kind !== 'archive' ? (entry.typeLabel ?? entry.name) : `${entry.name}, ${about(entry)}`
  return (
    <>
      <EntryIcon entry={entry} />
      <span className="row-name" title={details}>
        {entryName(entry)}
      </span>
      {version?.current && (
        <span className="mark">
          {version.pinned && <PushPinIcon weight="fill" aria-hidden />}
          {version.pinned ? 'Pinned' : 'Current'}
        </span>
      )}
      {notes.map((note) => (
        <span key={note} className="row-note">
          {note}
        </span>
      ))}
    </>
  )
}

/** Everything known about the library, filled in as folders are opened. */
function useListings(library: string) {
  const [listings, setListings] = useState<ReadonlyMap<string, Listing | Problem>>(new Map())
  // What has been asked for, so two callers share one answer.
  const asked = useRef(new Map<string, Promise<Listing | Problem>>())

  const load = useCallback(
    (path: string, again = false): Promise<Listing | Problem> => {
      const before = asked.current.get(path)
      if (before && !again) return before
      const answer: Promise<Listing | Problem> = call<Listing>('list', { library, path })
        .catch(asProblem)
        .then((found) => {
          // A newer request for the same folder has the better answer.
          if (asked.current.get(path) === answer) {
            setListings((all) => new Map(all).set(path, found))
          }
          return found
        })
      asked.current.set(path, answer)
      return answer
    },
    [library],
  )

  const refresh = useCallback(async () => {
    const paths = [...asked.current.keys()].toSorted((a, b) => a.length - b.length)
    for (const path of paths) await load(path, true)
  }, [load])

  useEffect(() => {
    void load('')
  }, [load])

  const isKnown = useCallback((path: string) => asked.current.has(path), [])

  return { listings, load, refresh, isKnown }
}

export function LibraryPanel(props: {
  library: string
  textScale: number
  platform: string
  open: Place | null
  filterRef: Ref<HTMLInputElement>
  onOpen: (entry: Entry) => void
  onAttachment: (entry: Entry) => void
  /** Shown above the tree, such as new files to review. */
  notice?: ReactNode
  /** The library was listed again. */
  onRefreshed: () => void
}) {
  const { library, open: opened } = props
  const { listings, load, refresh, isKnown } = useListings(library)
  const [expanded, setExpanded] = useState<ReadonlySet<string>>(new Set())
  const [active, setActive] = useState('')
  const [filter, setFilter] = useState('')
  const [says, setSays] = useState('')
  const [problem, setProblem] = useState<Problem | null>(null)
  const [menu, setMenu] = useState<{ entry: Entry; at: { x: number; y: number } } | null>(null)
  const [mapping, setMapping] = useState<Entry | null>(null)
  const closeMenu = useCallback(() => setMenu(null), [])
  const moreButton = useRef<HTMLButtonElement>(null)

  const wanted = filter.trim().toLowerCase()

  // Filtering looks through every folder, a few at a time. An archive is only
  // looked through once it was opened, because each one must be read for it.
  useEffect(() => {
    if (!wanted) return
    const stop = new AbortController()
    const look = async () => {
      const queue = ['']
      for (let seen = 0; queue.length > 0 && seen < MOST_FOLDERS; seen += 1) {
        if (stop.signal.aborted) return
        const path = queue.shift() ?? ''
        const known = await load(path)
        if ('entries' in known) {
          queue.push(...known.entries.filter((e) => isFolder(e) && (e.kind !== 'archive' || isKnown(e.path))).map((e) => e.path))
        }
      }
    }
    void look()
    return () => stop.abort()
  }, [wanted, load, isKnown])

  // When a file is opened from elsewhere, show where it is.
  useEffect(() => {
    if (opened?.library !== library) return
    const parts = opened.path.split('/')
    const above = parts.slice(1).map((_, i) => parts.slice(0, i + 1).join('/'))
    setExpanded((all) => new Set([...all, ...above]))
    for (const path of above) void load(path)
    setActive(opened.path)
  }, [library, load, opened])

  const rows = useMemo(() => {
    const found: Row[] = []
    const matches = (entry: Entry): boolean => {
      if (`${entryName(entry)} ${entry.name}`.toLowerCase().includes(wanted)) return true
      const inside = listings.get(entry.path)
      return !!inside && 'entries' in inside && inside.entries.some(matches)
    }
    const visit = (path: string, level: number, all: boolean) => {
      const listing = listings.get(path)
      if (!listing || !('entries' in listing)) return
      const entries = all ? listing.entries : listing.entries.filter(matches)
      // Newest first, where the order is known.
      const sorted = entries.toSorted((a, b) => (a.version?.rank ?? 1e9) - (b.version?.rank ?? 1e9))
      sorted.forEach((entry, i) => {
        found.push({ entry, level, position: i + 1, siblings: sorted.length })
        const named = `${entryName(entry)} ${entry.name}`.toLowerCase().includes(wanted)
        const isOpen = expanded.has(entry.path) || (wanted !== '' && !named)
        if (isFolder(entry) && isOpen) visit(entry.path, level + 1, all || named)
      })
    }
    visit('', 1, wanted === '')
    return found
  }, [expanded, listings, wanted])

  const isOpen = (entry: Entry) =>
    expanded.has(entry.path) ||
    (wanted !== '' && !`${entryName(entry)} ${entry.name}`.toLowerCase().includes(wanted))

  const expand = (index: number, open: boolean) => {
    const path = rows[index]?.entry.path
    if (path === undefined) return
    setExpanded((all) => {
      const next = new Set(all)
      if (open) next.add(path)
      else next.delete(path)
      return next
    })
    if (open) void load(path)
  }

  const openRow = (index: number) => {
    const entry = rows[index]?.entry
    if (!entry || entry.kind === 'link') return
    if (isFolder(entry)) expand(index, !isOpen(entry))
    else if (entry.kind === 'document') props.onOpen(entry)
    else props.onAttachment(entry)
  }

  const change = async (command: string, args: object) => {
    try {
      setProblem(null)
      await call(command, { library, ...args })
      await refresh()
    } catch (error) {
      setProblem(asProblem(error))
    }
  }

  const menuItems = (entry: Entry): MenuItem[] => {
    const what = entry.inArchive ? 'Show the archive in' : 'Show in'
    const where = `${what} ${props.platform === 'macos' ? 'Finder' : 'File Explorer'}`
    const items: MenuItem[] = []
    if (entry.kind === 'document') items.push({ label: 'Open', run: () => props.onOpen(entry) })
    if (entry.version) {
      const pinned = !entry.version.pinned
      items.push({
        label: pinned ? 'Pin as the current version' : 'Remove the pin',
        run: () => void change('pin', { path: entry.path, pinned }),
      })
    }
    if (entry.kind === 'folder' && !entry.inArchive && !ofViews(entry)) {
      items.push({ label: 'Set what this folder holds...', run: () => setMapping(entry) })
    }
    items.push(
      { label: where, run: () => void change('reveal', { path: entry.path }) },
      { label: 'Copy path', run: () => void navigator.clipboard.writeText(entry.path) },
    )
    return items
  }

  const row = (index: number): TreeRow => {
    const { entry, level, position, siblings } = rows[index] ?? (rows[0] as Row)
    return {
      key: entry.path,
      level,
      position,
      siblings,
      expanded: isFolder(entry) ? isOpen(entry) : undefined,
      content: <EntryRow entry={entry} />,
    }
  }

  const top = listings.get('')
  const at = rows.findIndex((r) => r.entry.path === active)
  const selected = rows[at]?.entry
  const folder = selected && (isFolder(selected) ? selected.path : selected.path.replace(/\/?[^/]*$/, ''))
  const listing = folder === undefined ? undefined : listings.get(folder)
  const newest =
    listing && 'entries' in listing
      ? listing.entries.find((e) => e.version?.rank === 0 && listing.entries.length > 1)
      : undefined

  const doRefresh = async () => {
    setSays('Refreshing')
    await refresh()
    setSays('Library is up to date')
    props.onRefreshed()
  }

  return (
    <>
      <div className="panel-head">
        <h2>Library</h2>
        <span className="quiet" role="status">
          {says}
        </span>
        <IconButton label="Refresh library (F5)" onClick={() => void doRefresh()}>
          <ArrowClockwiseIcon aria-hidden />
        </IconButton>
      </div>
      <div className="panel-filter">
        <input
          ref={props.filterRef}
          type="search"
          aria-label="Filter systems and files"
          placeholder="Filter systems and files"
          value={filter}
          onChange={(event) => setFilter(event.target.value)}
        />
      </div>
      {props.notice}
      {top && 'code' in top && (
        <FailurePanel title="Cannot show this library" code={top.code} detail={top.detail} />
      )}
      {top && 'entries' in top && (
        <>
          {top.problems.length > 0 && (
            <div className="panel-note">
              <Status tone="warning">
                {`The library rules file needs attention: ${top.problems[0]?.message ?? ''}`}
              </Status>
            </div>
          )}
          {rows.length > 0 ? (
            <Tree
              label="Systems and files"
              rows={rows.length}
              row={row}
              active={at}
              textScale={props.textScale}
              onActive={(index) => setActive(rows[index]?.entry.path ?? '')}
              onOpen={openRow}
              onExpand={expand}
              onMenu={(index, point) => {
                const entry = rows[index]?.entry
                if (entry) setMenu({ entry, at: point })
              }}
            />
          ) : (
            <p className="empty-note">
              {wanted
                ? `Nothing here is named "${filter.trim()}".`
                : 'This folder is empty. Add system folders to it, then refresh.'}
            </p>
          )}
        </>
      )}
      {problem && (
        <div className="panel-note">
          <Status tone="danger">{failureText(problem.code).what}</Status>
        </div>
      )}
      {listing && 'code' in listing && folder !== '' && (
        <div className="panel-note">
          <Status tone="danger">{failureText(listing.code).what}</Status>
        </div>
      )}
      {selected && (
        <div className="panel-foot">
          <p>{footText(selected)}</p>
          {newest && (
            <p className="quiet">
              {`Newest first, by ${orderText(newest)}${newest.version?.estimated ? ' (estimated)' : ''}.`}
              {listing && 'entries' in listing && listing.orderDiffersFromDisk
                ? ' The dates on disk say otherwise.'
                : ''}
            </p>
          )}
          {listing && 'entries' in listing && listing.unreadable > 0 && (
            <p>{`${count(listing.unreadable, 'item')} could not be read.`}</p>
          )}
          {listing && 'entries' in listing && listing.more && (
            <p>This folder has more items than are shown.</p>
          )}
          <button
            type="button"
            className="button small"
            aria-haspopup="menu"
            ref={moreButton}
            onClick={(event) => {
              const box = event.currentTarget.getBoundingClientRect()
              setMenu(menu ? null : { entry: selected, at: { x: box.left, y: box.top } })
            }}
          >
            <DotsThreeIcon aria-hidden />
            More actions
          </button>
        </div>
      )}
      {menu && (
        <Menu
          label={`Actions for ${entryName(menu.entry)}`}
          at={menu.at}
          items={menuItems(menu.entry)}
          onClose={closeMenu}
          button={moreButton}
        />
      )}
      {mapping && (
        <Menu
          label={`What ${mapping.name} holds`}
          at={{ x: 24, y: 160 }}
          items={['SSP', 'SAP', 'SAR', 'POAM', 'VulnReports', 'Other'].map((type) => ({
            label: TYPE_NAMES[type] ?? type,
            run: () => void change('mapFolder', { path: mapping.path, type }),
          }))}
          onClose={() => setMapping(null)}
        />
      )}
    </>
  )
}

const TYPE_NAMES: Record<string, string> = {
  SSP: 'System security plans',
  SAP: 'Assessment plans',
  SAR: 'Assessment results',
  POAM: 'Plans of action and milestones',
  VulnReports: 'Vulnerability reports',
  Other: 'Something else',
}
