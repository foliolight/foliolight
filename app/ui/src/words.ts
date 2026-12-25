// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import type { DocumentNotice, Entry, Node } from './types'
import type { Difference } from './view-types'

/** Plain sentences for every failure: what happened, then what to do. */
const FAILURES: Record<string, [string, string]> = {
  'too-large': [
    'This is larger than the size limit set for this computer.',
    'Ask the provider for a smaller file, or open it in another application.',
  ],
  'too-deep': [
    'This file is nested more deeply than Foliolight reads.',
    'Ask the provider to check how the file was made.',
  ],
  'string-too-long': [
    'One value in this file is too long to read safely.',
    'Ask the provider to check how the file was made.',
  ],
  'name-too-long': [
    'One field name in this file is too long to read safely.',
    'Ask the provider to check how the file was made.',
  ],
  'too-many-attributes': [
    'One element in this file has too many attributes to read safely.',
    'Ask the provider to check how the file was made.',
  ],
  dtd: [
    'This file uses an XML feature that Foliolight blocks for safety (a DTD).',
    'Ask the provider for a version without it.',
  ],
  entity: [
    'This file uses an XML feature that Foliolight blocks for safety (a custom entity).',
    'Ask the provider for a version without it.',
  ],
  alias: [
    'This file uses a YAML feature that Foliolight blocks for safety (an alias).',
    'Ask the provider for a version without it.',
  ],
  'unknown-format': [
    'This does not look like JSON, XML, YAML, CSV or an Excel workbook.',
    'It may have the wrong file name ending. Try opening it in another application.',
  ],
  'unexpected-end': [
    'The file ends too early. It looks damaged or incomplete.',
    'Copy it again, or ask the provider for a new copy.',
  ],
  syntax: [
    'The file is damaged, or it was not written correctly.',
    'Copy it again, or ask the provider for a new copy.',
  ],
  io: [
    'The file could not be read from the disk or network.',
    'Check that you are connected, then try again.',
  ],
  denied: [
    'You do not have permission to read this.',
    'Ask the person who manages the folder for access.',
  ],
  'archive-damaged': [
    'This is not a zip archive that Foliolight can read. It may be damaged.',
    'Download it again, or extract it with another application.',
  ],
  'archive-too-many': [
    'This archive has more files than Foliolight opens.',
    'Extract it, then add the folder to the library.',
  ],
  'archive-locked': [
    'This file is protected with a password.',
    'Extract the archive with its password, then open the file from the folder.',
  ],
  'archive-method': [
    'This archive was packed in a way Foliolight does not read.',
    'Extract it with another application, then open the file from the folder.',
  ],
  'inside-archive': [
    'This file is inside an archive, so another application cannot open it from here.',
    'Extract the archive first, then open the file from the folder.',
  ],
  'comments-archive': [
    'Comments are kept beside a file, and Foliolight never changes an archive.',
    'Extract the archive to add comments to the files in it.',
  ],
  locked: [
    'This file is protected with a password, or was saved by an old version of Office.',
    'Open it in Excel and save it as an .xlsx file without a password.',
  ],
  'other-format': [
    'These two files are in different formats, such as JSON and XML.',
    'Choose another file in the same format. JSON and YAML can be compared with each other.',
  ],
  'too-large-to-compare': [
    'This part of the file is too large to compare at once.',
    'Use a view, and compare its lists of records one at a time.',
  ],
  'cloud-only': [
    'This file is stored in the cloud and is not on this computer yet.',
    'Download it to read it here.',
  ],
  'path-not-allowed': [
    'Foliolight does not open names like this one, for safety.',
    'Ask the provider to rename the file.',
  ],
  'path-link': [
    'This is a link to another place, and Foliolight does not follow links here.',
    'Open the original folder instead.',
  ],
  'path-outside': [
    'This points outside the library folder, so Foliolight does not open it.',
    'Open the original folder instead.',
  ],
  'path-missing': ['This is no longer there.', 'Refresh the library to see what changed.'],
  'folder-too-deep': [
    'This folder is nested more deeply than Foliolight reads.',
    'Add the inner folder as its own library.',
  ],
  'folder-denied': [
    'You do not have permission to read this folder.',
    'Ask the person who manages it for access.',
  ],
  'folder-unreadable': [
    'This folder cannot be reached right now.',
    'Check that you are connected, then refresh.',
  ],
  'launch-blocked': [
    'Foliolight does not open this kind of file, because it can run programs.',
    'If you trust it, open it from the folder yourself.',
  ],
  'launch-blocked-by-setting': [
    'Opening this kind of file is turned off in the settings.',
    'You can change this under Settings, Files.',
  ],
  'not-markdown': [
    'This is not a Markdown file.',
    'Open it in its own application instead.',
  ],
  'not-an-image': [
    'This is not a picture that Foliolight can show.',
    'Open it in its own application instead.',
  ],
  'image-type-differs': [
    'This picture is not the type it says it is, so it is not shown.',
    'Show it in the source to see what is there.',
  ],
  'image-too-large': [
    'This picture is too large to show safely.',
    'Open it in its own application instead.',
  ],
  'bad-base64': [
    'The content kept in the document could not be decoded.',
    'Show it in the source to see what is there.',
  ],
  'attachment-too-large': [
    'This attachment is larger than the limit for showing it here.',
    'Open it in its own application instead.',
  ],
  'setting-refused': ['That setting could not be changed.', 'Check the value and try again.'],
  cancelled: ['Opening was cancelled.', 'Open the file again when you are ready.'],
  'export-off': ['Exporting is turned off in the settings.', 'Ask the person who manages Foliolight for you.'],
  'export-place': ['Foliolight cannot save under that name.', 'Choose another folder or name.'],
  'export-source': [
    'That is a file you have open here, and Foliolight never replaces those.',
    'Choose another name.',
  ],
  'export-exists': [
    'A file with that name is already there, and it was not replaced.',
    'Choose another name or folder.',
  ],
  'export-denied': ['You do not have permission to save there.', 'Choose another folder.'],
  'export-full': ['There is not enough free space to save the file.', 'Free some space, or choose another disk.'],
  'export-failed': [
    'The file could not be written.',
    'If it is open in another application, close it there and try again.',
  ],
  'other-loose': [
    'This file is not in the folder of a system, so there is no other file to look in.',
    'Add the folder that holds the packages as a library.',
  ],
  'other-none': [
    'This system has no file of that kind in the library.',
    'If it has one, say what its folder holds in the library panel.',
  ],
  'other-none-then': [
    'This system has no file of that kind from the same time or before.',
    'Look at its files in the library panel.',
  ],
  'other-no-view': [
    'No view says how records are named in that file, so the record cannot be found.',
    'Use Find to look for it.',
  ],
  'other-view-missing': [
    'The view that says how records are named in that file is not installed.',
    'Install it, or use Find to look for the record.',
  ],
  'no-view': ['This view is not installed any more.', 'Choose another view for this file.'],
  'settings-not-saved': [
    'Foliolight has no folder to keep your views in.',
    'Start it from a folder you can write to, or ask your administrator.',
  ],
  'pack-changed': [
    'This pack was changed after it was made or shown, so it was not used.',
    'Get it again from the publisher.',
  ],
  'pack-invalid': ['This folder is not a pack that Foliolight can use.', 'Choose the folder that holds pack.yaml, or ask the publisher.'],
  'pack-unsigned': ['Nothing vouches for this pack.', 'Install it only if you know where it came from.'],
  'pack-revoked': ['This pack is signed with a key that is no longer trusted.', 'Ask the publisher for a new one.'],
  'pack-policy': ['Your organization allows only signed or approved packs.', 'Ask the person who manages Foliolight for you.'],
  'pack-clash': ['Another pack already has something in this one.', 'Remove the other pack first.'],
  'pack-exists': ['A different pack with this name and version is installed.', 'Remove that one first.'],
  'pack-not-saved': ['The packs on this computer could not be changed.', 'Check that you can write to the Foliolight settings folder, then try again.'],
  'no-pack': ['This pack is no longer there.', 'Look for it again.'],
  'trust-unreadable': ['The list of trusted keys has mistakes.', 'Correct trust.yaml in the settings folder.'],
  'trust-policy': ['Your organization decides which keys are trusted.', 'Ask the person who manages Foliolight for you.'],
  'key-no-match': ['This pack is not signed with that key.', 'Ask the publisher which key they sign with.'],
  'key-unreadable': ['This is not a public key that Foliolight can use.', 'Ask the publisher for their minisign public key.'],
  'key-publisher': ['This is not a publisher name.', 'Use small letters, digits and hyphens.'],
  'key-revoked': ['This key was withdrawn.', 'Ask the publisher for a new one.'],
  'update-none': ['There is no release to compare with yet.', 'Try again later.'],
  'update-proxy': ['The proxy in the settings cannot be used.', 'Correct network.proxy in config.yaml.'],
  'update-refused': ['GitHub did not give an answer.', 'Try again later.'],
  'update-unreachable': ['GitHub could not be reached.', 'Check your connection, or ask whether github.com is blocked.'],
  'update-unreadable': ['The answer about updates could not be read.', 'Something on your network may have changed it.'],
  'no-key': ['This key is not trusted here.', 'Check the key ID.'],
  'view-id': ['This view cannot be saved under that id.', 'Use small letters, digits and dashes, like my-team/scan-report.'],
  'view-not-saved': ['The view could not be saved.', 'Check that you can write to the Foliolight settings folder, then try again.'],
  'view-in-library': [
    'Foliolight does not write views into a library.',
    'Choose a folder outside your libraries.',
  ],
  'view-mistakes': ['The view still has something to correct.', 'See the list of what to correct, then save again.'],
  'view-exists': ['There is already a view with this id.', 'Choose another id, or change the view you have.'],
  'comments-denied': [
    'Foliolight does not have permission to write in this folder.',
    'Ask the person who manages the folder for write access, or copy the documents to a folder you can write to.',
  ],
  'comments-read-only': [
    'This folder is on a disk that can only be read.',
    'Copy the documents to a folder you can write to.',
  ],
  'comments-full': ['There is no space left to save comments here.', 'Free some space, then try again.'],
  'comments-no-write': [
    'Foliolight could not write in this folder.',
    'Security software or a lost connection can cause this. Try again, or ask your IT support.',
  ],
  'comments-link': [
    'The comments file here is a link, and Foliolight does not follow it.',
    'Replace it with the real file.',
  ],
  'comments-unread': [
    'The comments file of this folder could not be read.',
    'Check that you are connected and have access, then try again.',
  ],
  'comments-broken': [
    'The comments file of this folder has something Foliolight does not understand, so it was left alone.',
    'Correct .foliolight-comments.yaml in the folder, or use a newer Foliolight.',
  ],
  'comments-limit': ['The comments file of this folder would become too large.', 'Export and delete old comments first.'],
  'comments-busy': ['The comments file keeps changing while Foliolight saves.', 'Wait a moment, then try again.'],
  'comment-changed': [
    'Someone changed this comment after you opened it, so yours was not saved.',
    'Compare it with yours, then keep one of them.',
  ],
  'comment-gone': ['This comment was deleted by someone else.', 'Copy your text if you still need it.'],
  'comment-empty': ['The comment has no text.', 'Write something first.'],
  'comment-long': ['The comment is too long.', 'Split it into two.'],
  'comment-tags': ['There are too many tags, or one is too long.', 'Use up to 20 tags of 50 characters.'],
  'comment-place': ['That place is not in this version of the document.', 'Choose another place, or attach the comment to the whole document.'],
  'no-review': ['That review has been replaced by another.', 'Open the review again.'],
  'review-running': ['The files are still being checked.', 'Wait until checking finishes, or cancel it.'],
}

const UNKNOWN: [string, string] = [
  'Something went wrong in Foliolight.',
  'Try again. If it keeps happening, copy the technical details and report it.',
]

export function failureText(code: string): { what: string; next: string } {
  const [what, next] = FAILURES[code] ?? UNKNOWN
  return { what, next }
}

export function noticeText(notice: DocumentNotice): string {
  const line = notice.line?.toLocaleString() ?? '?'
  switch (notice.kind) {
    case 'extension-differs':
      return 'The content is a different format from what the file name says. It is shown as what it really is.'
    case 'duplicate-key':
      return `A field name appears twice in the same place, on line ${notice.firstLine?.toLocaleString() ?? '?'} and line ${line}. Both are shown.`
    case 'more-documents':
      return `This file holds more than one document. Only the first is shown. The next one starts on line ${line}.`
    case 'invalid-text':
      return 'Some characters could not be read and are shown as a replacement mark.'
    case 'older-encoding':
      return 'This file uses an older text encoding. If accented letters look wrong, ask for a UTF-8 copy.'
    case 'uneven-rows':
      return `${count(notice.rows ?? 0, 'row')} ${notice.rows === 1 ? 'has' : 'have'} more or fewer cells than the heading row.`
    case 'formulas':
      return `${count(notice.rows ?? 0, 'cell')} ${notice.rows === 1 ? 'was' : 'were'} calculated by a formula. The values are the ones saved in the file. Foliolight calculates nothing.`
    case 'hidden-sheets':
      return `Excel hides these sheets, and they are shown here: ${(notice.lines ?? []).join(', ')}`
    case 'lines-above': {
      const lines = notice.lines ?? []
      return `Above the table this file says: ${lines.join(' · ')}`
    }
    default:
      return 'Foliolight noticed something unusual in this file.'
  }
}

export function count(n: number, one: string, many = `${one}s`): string {
  return `${n.toLocaleString()} ${n === 1 ? one : many}`
}

export function fileSize(bytes: number): string {
  if (bytes < 1000) return count(bytes, 'byte')
  const units = ['KB', 'MB', 'GB']
  let value = bytes / 1000
  let unit = 0
  while (value >= 999.5 && unit < units.length - 1) {
    value /= 1000
    unit += 1
  }
  return `${value < 10 ? value.toFixed(1) : Math.round(value)} ${units[unit]}`
}

const two = (n: number) => String(n).padStart(2, '0')

/** A date as 2026-10-14, in local time. */
export function day(millis: number | null): string {
  if (millis === null) return 'No date'
  const date = new Date(millis)
  return `${date.getFullYear()}-${two(date.getMonth() + 1)}-${two(date.getDate())}`
}

/** The local day of a time written as 2026-10-14T23:30:00Z. */
export function dayOf(time: string): string {
  const millis = Date.parse(time)
  return Number.isNaN(millis) ? time.slice(0, 10) : day(millis)
}

const KINDS: Record<Node['kind'], string> = {
  object: 'Group of fields',
  list: 'List',
  text: 'Text',
  number: 'Number',
  boolean: 'Yes or no',
  null: 'Empty value',
  element: 'Element',
  attribute: 'Attribute',
  content: 'Text',
}

export function kindText(kind: Node['kind']): string {
  return KINDS[kind]
}

/** What is inside a node, such as "6 fields". */
export function insideText(node: Node): string {
  if (node.children === null) return ''
  if (node.kind === 'object') return count(node.children, 'field')
  if (node.kind === 'list') return count(node.children, 'item')
  if (node.kind === 'element' && node.preview === null) return count(node.children, 'part')
  return ''
}

export function orderText(entry: Entry): string {
  const basis = entry.version?.basis
  if (basis === 'document-date') return 'the date inside each file'
  if (basis === 'file-name') return 'the date or version in the file name'
  return 'the date each file was last changed'
}

export function entryName(entry: Entry): string {
  return entry.displayName ?? entry.name
}

/** A field name as words: `vendorDependency` as "Vendor dependency". */
export function nameText(name: string): string {
  const spaced = name
    .replace(/([a-z0-9])([A-Z])/g, '$1 $2')
    .replace(/([A-Z]+)([A-Z][a-z])/g, '$1 $2')
    .replace(/[-_]+/g, ' ')
    .trim()
  const words = spaced.split(/\s+/).map((w) => (/^[A-Z0-9]{2,}$/.test(w) ? w : w.toLowerCase()))
  const text = words.join(' ')
  return text.charAt(0).toUpperCase() + text.slice(1)
}

/** How a file differs from a published structure. */
export function differenceText(difference: Difference): string {
  switch (difference.kind) {
    case 'missing':
      return `Missing field: ${difference.field}`
    case 'wrong-type':
      return `Not in the expected form: ${difference.field} (${difference.found ?? 'unknown'})`
    case 'unknown':
      return `Extra field: ${difference.field}`
  }
}
