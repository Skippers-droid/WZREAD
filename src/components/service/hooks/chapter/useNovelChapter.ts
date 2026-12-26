import { useQuery } from '@tanstack/react-query'
import { fetchNovelChapter } from '~/components'
import type { NovelChapterContent } from '~/components/types/api'

export interface ProcessedParagraph {
  id: number
  text: string
  type: 'paragraph' | 'chat' | 'separator' | 'dialogue' | 'thought' | 'system'
}

interface UseNovelChapterProps {
  extensionId: string
  id: string
  chapterSlug: string
  enabled?: boolean
}

function processNovelText(text: string): ProcessedParagraph[] {
  const rawParagraphs = text.split('\n\n').filter((p) => p.trim().length > 0)
  
  return rawParagraphs.map((para, index) => {
    const trimmed = para.trim()
    
    // Detect chat-like messages: lines starting with [ and ending with ]
    const chatMatch = trimmed.match(/^\[([^\]]+)\]$/)
    if (chatMatch) {
      return {
        id: index,
        text: chatMatch[1],
        type: 'chat'
      }
    }
    
    // Detect scene separators: * * * or *** or ---
    if (/^\s*\*+\s*$/.test(trimmed) || /^\s*-{3,}\s*$/.test(trimmed)) {
      return { id: index, text: '* * *', type: 'separator' }
    }
    
    // Detect dialogue: lines starting with " or "
    if (/^["""].*["""]$/.test(trimmed) || /^[""].*[""]$/.test(trimmed)) {
      return { id: index, text: trimmed, type: 'dialogue' }
    }
    
    // Detect thoughts: *...* or _..._
    if (/^\*.*\*$/.test(trimmed) || /^_.*_$/.test(trimmed)) {
      return { id: index, text: trimmed.slice(1, -1), type: 'thought' }
    }
    
    // Detect system messages: starts with 'System' or similar patterns
    if (/^System[:：]/.test(trimmed) || /^\[System\]/i.test(trimmed)) {
      return { id: index, text: trimmed, type: 'system' }
    }
    
    // Regular paragraph
    return { id: index, text: trimmed, type: 'paragraph' }
  })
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
