import { useQuery } from '@tanstack/react-query'
import { fetchNovelChapter } from '~/components'
import type { NovelChapterContent } from '~/components/types/api'

export interface ProcessedParagraph {
  id: number
  text: string
  type: 'paragraph' | 'chat' | 'separator' | 'dialogue' | 'thought' | 'system' | 'heading'
}

interface UseNovelChapterProps {
  extensionId: string
  id: string
  chapterSlug: string
  enabled?: boolean
}

const HEADING_MARK = '\u0000'

const NAMED_ENTITIES: Record<string, string> = {
  nbsp: ' ',
  amp: '&',
  lt: '<',
  gt: '>',
  quot: '"',
  apos: "'",
  hellip: '…',
  mdash: '—',
  ndash: '–',
  lsquo: '‘',
  rsquo: '’',
  ldquo: '“',
  rdquo: '”',
}

const HEADING_PATTERNS: RegExp[] = [
  /^(?:chapter|chap\.?|ch\.?)\s+(?:\d+|[ivxlcdm]+|one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|thirteen|fourteen|fifteen|sixteen|seventeen|eighteen|nineteen|twenty|thirty|forty|fifty)(?:\b|[:.\-\s])/i,
  /^(?:prologue|epilogue|interlude|preface|afterword|bonus|extra|side story)\b/i,
  /^(?:volume|vol\.?)\s+(?:\d+|[ivxlcdm]+)\b/i,
  /^第\s*[0-9零〇一二三四五六七八九十百千万两]+\s*[章节回卷部篇]/,
  /^(?:\d{1,4})[.、]\s*\S+/,
]

function decodeEntities(input: string): string {
  return input.replace(/&(#x?[0-9a-f]+|[a-z]+);/gi, (match, code: string) => {
    if (code[0] === '#') {
      const hex = code[1]?.toLowerCase() === 'x'
      const value = parseInt(hex ? code.slice(2) : code.slice(1), hex ? 16 : 10)
      if (Number.isFinite(value) && value > 0 && value <= 0x10ffff) {
        return String.fromCodePoint(value)
      }
      return match
    }
    return NAMED_ENTITIES[code.toLowerCase()] ?? match
  })
}

function stripBrokenHtml(raw: string): string {
  let text = raw.replace(/\r\n?/g, '\n')
  text = text.replace(/<(script|style|noscript)[^>]*>[\s\S]*?<\/\1\s*>/gi, '')
  text = text.replace(/<!--[\s\S]*?-->/g, '')
  text = text.replace(
    /<\s*(h[1-6])\b[^>]*>([\s\S]*?)<\s*\/\s*\1\s*>/gi,
    (_m, _tag, inner: string) => `\n\n${HEADING_MARK}${inner.replace(/<[^>]+>/g, '')}\n\n`,
  )
  text = text.replace(/<\s*br\s*\/?\s*>/gi, '\n')
  text = text.replace(/<\s*hr\b[^>]*>/gi, '\n\n* * *\n\n')
  text = text.replace(
    /<\s*\/\s*(p|div|li|tr|blockquote|section|article|h[1-6]|pre)\s*>/gi,
    '\n\n',
  )
  text = text.replace(/<[^>]*>/g, '')
  text = text.replace(/<\s*\/?[a-z][^>]*$/i, '\n')
  return decodeEntities(text)
}

function normalizeWhitespace(text: string): string {
  return text
    .replace(/[\u200b-\u200d\ufeff]/g, '')
    .replace(/\u00a0/g, ' ')
    .replace(/\t/g, ' ')
    .split('\n')
    .map((line) => line.replace(/[ \f\v]+/g, ' ').trim())
    .join('\n')
    .replace(/\n{3,}/g, '\n\n')
    .trim()
}

function isHeadingLine(line: string): boolean {
  if (line.startsWith(HEADING_MARK)) return true
  const trimmed = line.trim()
  if (!trimmed || trimmed.length > 120) return false
  if (trimmed.split(/\s+/).length > 12) return false
  return HEADING_PATTERNS.some((pattern) => pattern.test(trimmed))
}

function classify(trimmed: string): ProcessedParagraph['type'] {
  const chatMatch = trimmed.match(/^\[([^\]]+)\]$/)
  if (chatMatch) return 'chat'
  if (/^\s*\*+\s*$/.test(trimmed) || /^\s*-{3,}\s*$/.test(trimmed)) return 'separator'
  if (/^[""\u201c\u201d].*[""\u201c\u201d]$/.test(trimmed)) return 'dialogue'
  if (/^\*.*\*$/.test(trimmed) || /^_.*_$/.test(trimmed)) return 'thought'
  if (/^System[:：]/.test(trimmed) || /^\[System\]/i.test(trimmed)) return 'system'
  return 'paragraph'
}

function toParagraph(trimmed: string): { text: string; type: ProcessedParagraph['type'] } {
  const type = classify(trimmed)
  if (type === 'chat') {
    const match = trimmed.match(/^\[([^\]]+)\]$/)
    return { text: match ? match[1] : trimmed, type }
  }
  if (type === 'separator') return { text: '* * *', type }
  if (type === 'thought') return { text: trimmed.slice(1, -1), type }
  return { text: trimmed, type }
}

function processNovelText(text: string): ProcessedParagraph[] {
  const normalized = normalizeWhitespace(stripBrokenHtml(text))
  if (!normalized) return []

  const blocks = normalized.split(/\n{2,}/)
  const paragraphs: ProcessedParagraph[] = []

  const push = (value: { text: string; type: ProcessedParagraph['type'] }) => {
    if (!value.text.trim()) return
    paragraphs.push({ id: paragraphs.length, ...value })
  }

  for (const block of blocks) {
    const lines = block.split('\n').map((line) => line.trim()).filter(Boolean)
    if (lines.length === 0) continue

    if (lines.every(isHeadingLine)) {
      for (const line of lines) {
        push({ text: line.replace(HEADING_MARK, '').trim(), type: 'heading' })
      }
      continue
    }

    let buffer: string[] = []
    const flush = () => {
      if (buffer.length === 0) return
      push(toParagraph(buffer.join('\n')))
      buffer = []
    }

    for (const line of lines) {
      if (isHeadingLine(line)) {
        flush()
        push({ text: line.replace(HEADING_MARK, '').trim(), type: 'heading' })
      } else {
        buffer.push(line)
      }
    }
    flush()
  }

  return paragraphs
}

export function useNovelChapter({
  extensionId,
  id,
  chapterSlug,
  enabled = true,
}: UseNovelChapterProps) {
  const { data, isLoading, error, refetch } = useQuery({
    queryKey: ['novelChapter', extensionId, id, chapterSlug],
    queryFn: () => fetchNovelChapter(extensionId, id, chapterSlug),
    enabled: enabled && !!extensionId && !!id && !!chapterSlug,
    staleTime: 5 * 60 * 1000,
  })

  const processedParagraphs = data?.text ? processNovelText(data.text) : []

  return {
    novelChapter: (data ?? null) as NovelChapterContent | null,
    paragraphs: processedParagraphs,
    isLocked: data?.is_locked ?? false,
    isLoading,
    error: error as Error | null,
    refetch,
  }
}
