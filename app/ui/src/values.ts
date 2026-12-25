// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import type { Cell, Dataset, Field, Filter, Group, Json, Section, Shape, Widget } from './view-types'

export const NOT_STATED = 'Not stated'

/**
 * A date as the file has it. The time zone is kept and never converted, so
 * the screen, the file and an export always agree.
 */
export function dateText(text: string, withTime: boolean): string {
  const found = /^(\d{4}-\d{2}-\d{2})(?:[T ](\d{2}:\d{2})(?::\d{2}(?:\.\d+)?)?\s*(Z|[+-]\d{2}:?\d{2})?)?$/i.exec(
    text.trim(),
  )
  if (!found) return text
  const [, day, time, zone] = found
  if (!withTime || !time) return day ?? text
  const place = zone ? ` ${/^z$/i.test(zone) ? 'UTC' : `UTC${zone}`}` : ''
  return `${day} ${time}${place}`
}

const PLAIN: Shape = { format: 'text', labels: [], badges: [] }

/** One value in words, by the format the view gives it. */
export function valueText(text: string, shape: Shape = PLAIN): string {
  const label = shape.labels.find(([value]) => value === text)?.[1]
  if (label) return label
  switch (shape.format) {
    case 'date':
      return dateText(text, false)
    case 'datetime':
      return dateText(text, true)
    case 'boolean':
      return { true: 'Yes', false: 'No' }[text.toLowerCase()] ?? text
    case 'percent':
      return Number.isFinite(Number(text)) && text.trim() !== '' ? `${text}%` : text
    case 'control-id':
      return text.toUpperCase()
    case 'number':
    case 'count': {
      // Long numbers get separators. Anything unusual stays as written.
      const plain = /^-?\d{5,15}$/.test(text)
      return plain ? Number(text).toLocaleString() : text
    }
    default:
      return text
  }
}

export function plainText(value: Json): string {
  return typeof value === 'string' ? value : JSON.stringify(value)
}

/** What a dataset calls its fields and values, for charts and filters. */
export class Terms {
  private readonly shapes = new Map<string, Shape>()

  constructor(
    readonly dataset: Dataset,
    sections: Section[],
  ) {
    const learn = (field: string | null, labels: [string, string][], format?: string) => {
      if (!field) return
      const known = this.shapes.get(field) ?? this.usual(field)
      this.shapes.set(field, {
        format: format ?? known.format,
        labels: [...known.labels, ...labels],
        badges: known.badges,
      })
    }
    const visit = (section: Section) => {
      if (section.dataset === dataset.id) {
        for (const w of section.widgets ?? []) {
          learn(w.group, w.labels)
          learn(w.then ?? null, w.thenLabels)
        }
        if (Array.isArray(section.columns)) {
          for (const c of section.columns) learn(c.field, c.labels)
        }
      }
      section.sections.forEach(visit)
    }
    sections.forEach(visit)
  }

  private usual(field: string): Shape {
    const type = this.field(field)?.type
    return { ...PLAIN, format: type === 'boolean' ? 'boolean' : type === 'date' ? 'date' : 'text' }
  }

  field(id: string): Field | undefined {
    return this.dataset.fields.find((f) => f.id === id)
  }

  name(field: string): string {
    return this.field(field)?.label ?? field
  }

  value(field: string, text: string): string {
    return valueText(text, this.shapes.get(field) ?? this.usual(field))
  }

  group(field: string, group: Group): string {
    if (group.kind === 'not-stated') return NOT_STATED
    if (group.kind === 'other') return `${Number(group.value).toLocaleString()} other values`
    if (group.kind === 'unreadable') return 'Not in the expected form'
    return this.value(field, group.value)
  }

  /** A filter in words, such as "Overdue: Yes". */
  filter(filter: Filter): string {
    const list = (name: string) => (filter[name] as Filter[]).map((f) => this.filter(f))
    if ('all' in filter) return list('all').join(', and ')
    if ('any' in filter) return list('any').join(', or ')
    if ('not' in filter) return `Not (${this.filter(filter.not as Filter)})`
    const field = String(filter.field)
    const [test, given] = Object.entries(filter).find(([name]) => name !== 'field') ?? ['', null]
    const one = (value: Json) => this.value(field, typeof value === 'string' ? value : String(value))
    const many = (value: Json) => (value as Json[]).map(one).join(' or ')
    const words: Record<string, () => string> = {
      equals: () => one(given),
      notEquals: () => `not ${one(given)}`,
      in: () => many(given),
      notIn: () => `not ${many(given)}`,
      exists: () => (given === false ? NOT_STATED : 'Stated'),
      missing: () => (given === false ? 'Stated' : NOT_STATED),
      unreadable: () => 'Not in the expected form',
      before: () => `before ${bound(given)}`,
      after: () => `after ${bound(given)}`,
      between: () => (given as Json[]).map(bound).join(' to '),
      contains: () => `contains "${plainText(given)}"`,
    }
    return `${this.name(field)}: ${words[test]?.() ?? periodText(String(given))}`
  }
}

function bound(value: Json): string {
  return plainText(value)
}

const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec']

/** A period such as 2026-10 as "Oct 2026". */
export function periodText(period: string): string {
  const month = /^(\d{4})-(\d{2})$/.exec(period)
  if (month) return `${MONTHS[Number(month[2]) - 1] ?? month[2]} ${month[1]}`
  const week = /^(\S+) week$/.exec(period)
  return week ? `Week of ${week[1]}` : period
}

export function cellText(cell: Cell, shape: Shape): string {
  if (cell === null) return NOT_STATED
  return typeof cell === 'string' ? valueText(cell, shape) : cell.unreadable
}

export function share(part: number, whole: number): string {
  if (whole === 0) return ''
  const percent = (part / whole) * 100
  if (percent > 0 && percent < 1) return 'under 1%'
  if (percent > 99 && percent < 100) return 'over 99%'
  return `${Math.round(percent)}%`
}

/** The filters behind one number of a chart. */
export function filtersOf(section: Section, widget: Widget, ...groups: Group[]): Filter[] {
  const all = [section.filter, widget.filter, ...groups.map((g) => g.filter)]
  return all.filter((f): f is Filter => f !== null)
}
