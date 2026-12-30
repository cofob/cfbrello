export const colors = ["gray", "red", "orange", "yellow", "green", "teal", "blue", "purple", "pink"] as const;
export type Color = (typeof colors)[number];

export const styles = ["soft", "plain", "vivid", "mesh", "dots", "grid", "stripes"] as const;
export type Style = (typeof styles)[number];

export interface Preferences {
  accent: Color | null;
  density: "compact" | "comfortable" | "dense";
  corners: "normal" | "square" | "round";
  list_width: "normal" | "narrow" | "wide";
  list_surface: "solid" | "glass";
  hide_covers: boolean;
  hide_done: boolean;
  still: boolean;
  week_start: number | null;
  clock: "auto" | "h12" | "h24";
  start_page: "boards" | "last" | "inbox" | "planner";
}
export interface Image {
  id: number;
  name: string;
  size: number;
}
export interface Me {
  mcp_url: string;
  max_upload: number;
  revision: number;
  preferences: Preferences;
}
export interface Board {
  id: number;
  name: string;
  color: Color;
  starred: boolean;
  archived: boolean;
  archived_at?: string;
  cards: number;
  style: Style;
  image_id: number | null;
  dim: number;
}
export interface List {
  id: number;
  board_id: number | null;
  name: string;
  color: Color;
  archived: boolean;
  archived_at?: string;
  mark_cards: Mark;
  add_label_id: number | null;
  collects_done: boolean;
  archive_after_days: number | null;
  sort_cards: Sort;
  takes_due: Takes;
}
export const sorts = { manual: "By hand", oldest: "Oldest first", newest: "Newest first", due: "By due date" };
export type Sort = keyof typeof sorts;
export const takes = { none: "No", today: "Today", week: "This week", later: "Later" };
export type Takes = keyof typeof takes;
export type Mark = "keep" | "done" | "open";
/** 0 removes the label or the time. */
export type ListPatch = Partial<Pick<List, "name" | "color" | "archived" | "mark_cards" | "collects_done" | "sort_cards" | "takes_due"> & { add_label_id: number; archive_after_days: number }>;
export interface Label {
  id: number;
  name: string;
  color: Color;
}
export interface Card {
  id: number;
  list_id: number;
  title: string;
  /** Local date, or local date and time, as in `due`. */
  start: string | null;
  due: string | null;
  done: boolean;
  archived: boolean;
  labels: Label[];
  has_description: boolean;
  checklist_done: number;
  checklist_total: number;
  comments: number;
  attachments: number;
  /** When it, its list, or its board went to the archive. */
  archived_at?: string;
  cover: number | null;
  /** The event in Google Calendar that decides about the title and the dates. */
  event_url: string | null;
  repeats: boolean;
}
export interface LocatedCard extends Card {
  list: string;
  board_id: number | null;
  board: string | null;
}
export interface ArchivedCard extends LocatedCard {
  /** When the card, its list, or its board went to the archive. */
  archived_at: string;
}
export interface SearchHit extends LocatedCard {
  snippet: string;
}
export interface ListWithCards extends List {
  cards: Card[];
}
export interface BoardWithLists extends Board {
  lists: ListWithCards[];
}
export interface ChecklistItem {
  id: number | null;
  text: string;
  done: boolean;
}
export interface Checklist {
  id: number;
  name: string;
  items: ChecklistItem[];
}
export interface Attachment {
  id: number;
  card_id: number;
  name: string;
  mime: string;
  size: number;
  created_at: string;
}
export interface Comment {
  id: number;
  body: string;
  actor: string;
  created_at: string;
  edited_at: string | null;
}
export interface Activity {
  id: number;
  actor: string;
  kind: string;
  data: Record<string, string | null>;
  created_at: string;
}
export interface CardDetails extends LocatedCard {
  description: string;
  created_at: string;
  updated_at: string;
  checklists: Checklist[];
  files: Attachment[];
  discussion: Comment[];
  mentioned_in: LocatedCard[];
  history: Activity[];
}
export interface CardPatch {
  title?: string;
  description?: string;
  start?: string;
  due?: string;
  done?: boolean;
  archived?: boolean;
  label_ids?: number[];
  cover?: number;
}
export interface BoardPatch {
  name?: string;
  color?: Color;
  starred?: boolean;
  archived?: boolean;
  style?: Style;
  image_id?: number;
  dim?: number;
}
export interface Archive {
  boards: Board[];
  lists: List[];
  cards: LocatedCard[];
}
export interface Connection {
  id: number;
  client: string;
  write: boolean;
  app: boolean;
  created_at: number;
  last_used_at: number | null;
}
export interface GoogleCalendar {
  id: string;
  name: string;
  shown: boolean;
  /** The board on which the events become cards. */
  board_id: number | null;
  label_id: number | null;
}
export interface GoogleStatus {
  available: boolean;
  connected: boolean;
  calendars: GoogleCalendar[];
  synced_at: number;
  error: string | null;
}
export interface GoogleEvent {
  id: string;
  title: string;
  /** Local date, or local date and time. */
  start: string;
  last_day: string;
  url: string;
}
export interface Consent {
  client: string;
  verified_host: string | null;
  redirect_to: string;
  loopback: boolean;
  write: boolean;
  app: boolean;
}
