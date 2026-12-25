// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

export interface Piece {
  text: string
  kind: 'key' | 'string' | 'number' | 'word' | 'mark' | null
}

type Format = 'JSON' | 'XML' | 'YAML' | 'CSV' | 'XLSX' | null

const JSON_PARTS =
  /("(?:[^"\\]|\\.)*"?)(\s*:)?|(-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?)|\b(true|false|null)\b|([{}[\],:])/g
const XML_PARTS = /(<!--.*?(?:-->|$))|(<[/?!]?)([\w:.-]+)|([\w:.-]+)(=)("[^"]*"?|'[^']*'?)|([/?]?>)/g
const YAML_PARTS = /^(\s*(?:- )*)([^\s#:'"][^:#]*?|"[^"]*"|'[^']*')(:)(?=\s|$)|(#.*$)|("[^"]*"?|'[^']*'?)/g

/**
 * Split one line into colored pieces. It looks at each line alone, so text
 * that runs over several lines keeps the plain color.
 */
export function highlight(line: string, format: Format): Piece[] {
  const pieces: Piece[] = []
  let last = 0
  const add = (text: string | undefined, kind: Piece['kind']) => {
    if (text) pieces.push({ text, kind })
  }
  const pattern = { JSON: JSON_PARTS, XML: XML_PARTS, YAML: YAML_PARTS, CSV: null, XLSX: null }[format ?? 'CSV']
  if (!pattern) return [{ text: line, kind: null }]
  for (const match of line.matchAll(pattern)) {
    add(line.slice(last, match.index), null)
    last = match.index + match[0].length
    if (format === 'JSON') {
      add(match[1], match[2] ? 'key' : 'string')
      add(match[2], 'mark')
      add(match[3], 'number')
      add(match[4], 'word')
      add(match[5], 'mark')
    } else if (format === 'XML') {
      add(match[1], 'mark')
      add(match[2], 'mark')
      add(match[3], 'key')
      add(match[4], 'word')
      add(match[5], 'mark')
      add(match[6], 'string')
      add(match[7], 'mark')
    } else {
      add(match[1], 'mark')
      add(match[2], 'key')
      add(match[3], 'mark')
      add(match[4], 'mark')
      add(match[5], 'string')
    }
  }
  add(line.slice(last), null)
  return pieces
}
