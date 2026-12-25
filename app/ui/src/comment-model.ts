// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import type { Problem } from './api'

export type CommentStatus = 'open' | 'resolved' | 'accepted-risk' | 'info'
export type Severity = 'low' | 'moderate' | 'high'
export type CommentState = 'attached' | 'relocated' | 'changed' | 'orphaned' | 'unread'

export interface ReviewComment {
  id: string
  title: string
  wholeFile: boolean
  state: CommentState
  /** Where it is in the open file. Empty when it is not there. */
  address: string
  line: number
  /** What the place says now, when that is not what it said. */
  now: string | null
  excerpt: string | null
  text: string
  author: string
  created: string
  updated: string
  status: CommentStatus
  severity: Severity | null
  tags: string[]
  seenIn: { file: string; state: string; at: string }[]
}

export interface CommentsAnswer {
  comments: ReviewComment[]
  /** Comments in the same folder that are about other files. */
  others: number
  problem: { code: string; detail?: string } | null
  exists: boolean
  file: string
  folder: string | null
  mixed: boolean
  synced: boolean
  author: string
  noticed: boolean
  /** What to remember once the notice was read. */
  notice: string
}

/** The part of the document that is selected. */
export interface Spot {
  address: string
  title: string
  view: string | null
}

/** A comment being written. It is kept while other parts are looked at. */
export interface Draft {
  /** The comment being changed, or null for a new one. */
  id: string | null
  updated: string
  /** Null for the whole document. */
  spot: Spot | null
  text: string
  status: CommentStatus
  severity: Severity | null
  tags: string
  /** The writer's name, while it is asked for. */
  name?: string
  problem: Problem | null
}

export const STATUSES: [CommentStatus, string][] = [
  ['open', 'Open'],
  ['resolved', 'Resolved'],
  ['accepted-risk', 'Accepted risk'],
  ['info', 'Information'],
]

export const SEVERITIES: [Severity, string][] = [
  ['low', 'Low'],
  ['moderate', 'Moderate'],
  ['high', 'High'],
]

export function statusName(status: CommentStatus): string {
  return STATUSES.find(([id]) => id === status)?.[1] ?? status
}

export function severityName(severity: Severity): string {
  return SEVERITIES.find(([id]) => id === severity)?.[1] ?? severity
}

/** Whether a comment is on a place or on something inside it. */
export function isOn(comment: ReviewComment, address: string): boolean {
  return isWithin(comment.address, address)
}

/** Whether a place is another one, or inside it. */
export function isWithin(place: string, address: string): boolean {
  if (!address || !place) return false
  return place === address || place.startsWith(`${address}/`)
}

/** How many comments an outline row stands for. An open row has its own only. */
export function countOn(comments: ReviewComment[], address: string, isOpen: boolean): number {
  if (!address) return 0
  return comments.filter((c) => (isOpen ? c.address === address : isOn(c, address))).length
}

/** Which comments are listed: on what is selected, on the document as a whole, or all. */
export type Scope = 'record' | 'document' | 'all'

export function inScope(comments: ReviewComment[], spot: Spot | null, scope: Scope): ReviewComment[] {
  if (scope === 'all') return comments
  if (scope === 'document') return comments.filter((c) => c.wholeFile)
  const there = (c: ReviewComment) => c.state !== 'orphaned' && c.state !== 'unread'
  return comments.filter((c) => !!spot && there(c) && isOn(c, spot.address))
}

export interface Groups {
  here: ReviewComment[]
  file: ReviewComment[]
  lost: ReviewComment[]
}

/** In the order of the document. Whole-document comments come first. */
export function group(comments: ReviewComment[], spot: Spot | null, status: CommentStatus | 'all'): Groups {
  const wanted = comments.filter((c) => status === 'all' || c.status === status)
  const sorted = wanted.toSorted((a, b) => a.line - b.line || a.created.localeCompare(b.created))
  const found = sorted.filter((c) => c.state !== 'orphaned' && c.state !== 'unread')
  const here = (c: ReviewComment) => !!spot && isOn(c, spot.address)
  return {
    here: found.filter(here),
    file: found.filter((c) => !here(c)),
    lost: sorted.filter((c) => c.state === 'orphaned' || c.state === 'unread'),
  }
}

/** "3 comments (1 changed, 1 not found)" for the status bar. */
export function summary(comments: ReviewComment[]): string {
  if (comments.length === 0) return ''
  const count = (state: CommentState) => comments.filter((c) => c.state === state).length
  const [changed, lost] = [count('changed'), count('orphaned')]
  const parts = [changed && `${changed} changed`, lost && `${lost} not found`].filter(Boolean)
  const all = `${comments.length.toLocaleString()} ${comments.length === 1 ? 'comment' : 'comments'}`
  return parts.length > 0 ? `${all} (${parts.join(', ')})` : all
}

/** Two excerpts, each from just before the first difference. */
export function apart(then: string, now: string): { before: string; after: string } | null {
  if (then === now) return null
  let same = 0
  while (same < then.length && then[same] === now[same]) same += 1
  const start = then.lastIndexOf(' ', Math.max(0, same - 25)) + 1
  if (same < 40 || start === 0) return { before: then, after: now }
  return { before: `…${then.slice(start)}`, after: `…${now.slice(start)}` }
}

export function splitTags(text: string): string[] {
  return [...new Set(text.split(',').map((t) => t.trim()))].filter(Boolean)
}
