export interface Source {
  id: number
  source_name: string
  source_link: string
  source_cover: string | null
  is_active: boolean
  created_at: string
  updated_at: string
}

export interface SourceWithExtensions extends Source {
  loaded_extensions?: string | null
  loaded_extensions_active?: string | null
  loaded_extension_ids?: string | null
  extensions?: Array<{
    id: string
    name?: string
    kind?: string
    is_active?: boolean
    is_loaded?: boolean
    download_status?: string
  }>
}

export interface Comic {
  id: number
  extension_id: string
  ext_id: string
  slug: string
  title: string
  alt_title: string | null
  author: string | null
  description: string | null
  cover: string | null
  status: string | null
  type_: string | null
  favorite: boolean
  tag_id: number | null
  last_read: string | null
  created_at: string
  updated_at: string
  latest_chapter: number | null
  latest_chapter_date: string | null
  published_date: string | null
  last_checked_at: string | null
  next_check_at: string | null
}

export interface Tag {
  id: number
  name: string
  color: string | null
  sort_order: number
  created_at: string
}

export interface SaveComicInput {
  extension_id: string
  id: string
  slug: string
  title: string
  alt_title?: string
  author?: string
  description?: string
  cover?: string
  status?: string
  type?: string
  favorite?: boolean
  tag_id?: number
  latest_chapter?: number | null
  latest_chapter_date?: string | null
  published_date?: string | null
}

export interface SaveTagInput {
  name: string
  color?: string
  sort_order?: number
}

export interface ReorderTagsInput {
  tag_ids: number[]
}

export interface ChapterHistoryEntry {
  chapter_number: number
  chapter_slug: string
  title: string | null
  page_number: number
  read_at: string
  cover?: string | null
}

export interface ReadingHistoryResponse {
  history: Record<string, ChapterHistoryEntry>
  last_read: ChapterHistoryEntry | null
  total_chapters: number
}

export interface UserSettings {
  user_agent: string
  [key: string]: any
}

export interface ChapterImagesResult {
  images: string[]
  total: number
  page: number
  per_page: number
  has_more: boolean
  success?: boolean
  cached?: boolean
  media_type?: 'image' | 'video' | 'text'
  stream_url?: string | null
  streams?: Array<{ url: string; label: string; type: string }>
  text?: string
  paragraphs?: string[]
  [key: string]: any
}

export interface NovelChapterContent {
  slug: string
  number: number
  title: string
  text: string
  is_locked: boolean
}

export interface DownloadChapterInput {
  extension_id: string
  source_link: string
  id: string
  chapter_number: number
  chapter_slug: string
  chapter_title?: string
  comic_title: string
  comic_id: number
  per_page?: number
}

export interface DownloadChapterResponse {
  success: boolean
  path: string
  title: string
  comic_title: string
  chapter_number: number
  page_count?: number
  already_downloaded?: boolean
}

export interface ThemeColors {
  primary?: string
  primary_light?: string
  primary_dark?: string
  secondary?: string
  secondary_light?: string
  secondary_dark?: string
  error?: string
  error_light?: string
  error_dark?: string
  warning?: string
  warning_light?: string
  warning_dark?: string
  info?: string
  info_light?: string
  info_dark?: string
  success?: string
  success_light?: string
  success_dark?: string
  background?: string
  surface?: string
  elevated?: string
  text?: string
  text_secondary?: string
  text_disabled?: string
  action_active?: string
  action_hover?: string
  action_selected?: string
  action_disabled?: string
  action_disabled_background?: string
  action_focus?: string
  divider?: string
  accent?: string
  accent_light?: string
  accent_dark?: string
  glass?: string
  glass_light?: string
  glass_dark?: string
  // Custom colors for component-specific theming
  sidebar_bg?: string
  sidebar_border?: string
  sidebar_hover?: string
  sidebar_active?: string
  card_bg?: string
  card_border?: string
  card_hover?: string
  input_bg?: string
  input_border?: string
  input_focus?: string
  button_primary?: string
  button_primary_hover?: string
  button_secondary?: string
  button_secondary_hover?: string
  button_outlined?: string
  button_outlined_hover?: string
  button_text?: string
  button_text_hover?: string
  chip_bg?: string
  chip_hover?: string
  tooltip_bg?: string
  tooltip_text?: string
  scrollbar_track?: string
  scrollbar_thumb?: string
  scrollbar_thumb_hover?: string
}

export interface ThemeComponentOverrides {
  // MUI component style overrides
  MuiButton?: Record<string, any>
  MuiIconButton?: Record<string, any>
  MuiCard?: Record<string, any>
  MuiCardContent?: Record<string, any>
  MuiPaper?: Record<string, any>
  MuiDrawer?: Record<string, any>
  MuiAppBar?: Record<string, any>
  MuiToolbar?: Record<string, any>
  MuiList?: Record<string, any>
  MuiListItem?: Record<string, any>
  MuiListItemButton?: Record<string, any>
  MuiListItemIcon?: Record<string, any>
  MuiListItemText?: Record<string, any>
  MuiTypography?: Record<string, any>
  MuiTextField?: Record<string, any>
  MuiInputBase?: Record<string, any>
  MuiOutlinedInput?: Record<string, any>
  MuiFilledInput?: Record<string, any>
  MuiInputLabel?: Record<string, any>
  MuiFormControl?: Record<string, any>
  MuiFormHelperText?: Record<string, any>
  MuiSelect?: Record<string, any>
  MuiMenu?: Record<string, any>
  MuiMenuItem?: Record<string, any>
  MuiPopover?: Record<string, any>
  MuiDialog?: Record<string, any>
  MuiDialogTitle?: Record<string, any>
  MuiDialogContent?: Record<string, any>
  MuiDialogActions?: Record<string, any>
  MuiTooltip?: Record<string, any>
  MuiChip?: Record<string, any>
  MuiAvatar?: Record<string, any>
  MuiDivider?: Record<string, any>
  MuiSwitch?: Record<string, any>
  MuiCheckbox?: Record<string, any>
  MuiRadio?: Record<string, any>
  MuiSlider?: Record<string, any>
  MuiTabs?: Record<string, any>
  MuiTab?: Record<string, any>
  MuiTable?: Record<string, any>
  MuiTableCell?: Record<string, any>
  MuiTableRow?: Record<string, any>
  MuiAccordion?: Record<string, any>
  MuiAccordionSummary?: Record<string, any>
  MuiAccordionDetails?: Record<string, any>
  MuiAlert?: Record<string, any>
  MuiSnackbar?: Record<string, any>
  MuiProgress?: Record<string, any>
  MuiCircularProgress?: Record<string, any>
  MuiLinearProgress?: Record<string, any>
  MuiSkeleton?: Record<string, any>
  MuiBackdrop?: Record<string, any>
  MuiModal?: Record<string, any>
  [key: string]: Record<string, any> | undefined
}

export interface ThemeShadows {
  sm?: string
  md?: string
  lg?: string
  xl?: string
  glass?: string
  neon?: string
}

export interface ThemeTypography {
  font_family?: string
  heading_font?: string
  h1?: TypographyStyle
  h2?: TypographyStyle
  h3?: TypographyStyle
  h4?: TypographyStyle
  h5?: TypographyStyle
  h6?: TypographyStyle
  subtitle1?: TypographyStyle
  subtitle2?: TypographyStyle
  body1?: TypographyStyle
  body2?: TypographyStyle
  button?: TypographyStyle
  caption?: TypographyStyle
  overline?: TypographyStyle
}

export interface TypographyStyle {
  font_size?: string
  font_weight?: number
  line_height?: number
  font_family?: string
  letter_spacing?: number
  text_transform?: string
}

export type ThemeLevel = 'basic' | 'custom' | 'high';

export interface ThemeFrame {
  slot: string;
  entry: string;
}

export interface Theme {
  name: string
  folder: string
  dark_mode: boolean
  description?: string
  colors?: ThemeColors
  shadows?: ThemeShadows
  typography?: ThemeTypography
  components?: ThemeComponentOverrides
  custom?: boolean
  level?: ThemeLevel
  apiVersion?: number
  style?: string
  permissions?: string[]
  frames?: ThemeFrame[]
}

export interface ThemeShadows {
  sm?: string
  md?: string
  lg?: string
  xl?: string
  glass?: string
  neon?: string
}

export interface ThemeTypography {
  font_family?: string
  heading_font?: string
  h1?: TypographyStyle
  h2?: TypographyStyle
  h3?: TypographyStyle
  h4?: TypographyStyle
  h5?: TypographyStyle
  h6?: TypographyStyle
  subtitle1?: TypographyStyle
  subtitle2?: TypographyStyle
  body1?: TypographyStyle
  body2?: TypographyStyle
  button?: TypographyStyle
  caption?: TypographyStyle
  overline?: TypographyStyle
}

export interface TypographyStyle {
  font_size?: string
  font_weight?: number
  line_height?: number
  font_family?: string
  letter_spacing?: number
  text_transform?: string
}

export interface ReadingProgress {
  id: number
  extension_id: string
  ext_id: string
  chapter_number: number
  chapter_slug: string
  page_number: number
  title: string | null
  cover: string | null
  last_read_at: string
}

export interface SaveReadingProgressInput {
  extension_id: string
  id: string
  chapter_number: number
  chapter_slug: string
  page_number: number
  title?: string
  cover?: string
}

export interface TrackerConfig {
  name: string
  api_key: string | null // MangaBaka: API key | MangaUpdates: username
  api_key_2: string | null // MangaUpdates: password/session token
  enabled: boolean
}

export interface TrackerInfo {
  name: string
  base_url: string
  my_path: string
  configured: boolean
  tracker: TrackerConfig | null
}

export interface TrackerStatus {
  trackers: TrackerInfo[]
}

export interface LibraryInfo {
  section: string
  cache_enabled: boolean
  indexing_enabled: boolean
}

export interface SectionSettingsResponse {
  section: string
  [key: string]: any
}