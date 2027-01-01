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
/** Each role can do what the ones before it can. */
export const roles = { viewer: "Viewer", commenter: "Commenter", editor: "Editor", admin: "Administrator" };
export type Role = keyof typeof roles;
export interface Person {
  id: number;
  name: string;
  /** The name for mentions. */
  handle: string;
}
export interface User extends Person {
  email: string | null;
  admin: boolean;
  time_zone: string | null;
}
export interface Account extends User {
  disabled: boolean;
  created_at: string;
  /** The owner of the site. Nobody can take the access away. */
  fixed: boolean;
}
export interface Member extends Person {
  admin: boolean;
}
export interface Team {
  id: number;
  name: string;
  color: Color;
  time_zone: string | null;
  week_start: number | null;
  /** This person can change the team. */
  admin: boolean;
  members: Member[];
}
export interface BoardMember extends Person {
  role: Role;
  from_team: boolean;
  guest: boolean;
}
export interface PublicAccess {
  /** The secret part of the address. Empty if the board is public, but this person cannot change it. */
  key: string | null;
  files: boolean;
  comments: boolean;
  people: boolean;
  history: boolean;
}
export interface Access {
  /** Null is no access for members of the team without their own role. */
  team_role: Role | null;
  members: BoardMember[];
  public: PublicAccess;
}
export interface Invitation {
  id: number;
  by: string;
  email: string | null;
  team: string | null;
  board: string | null;
  role: Role;
  /** Unix seconds. */
  expires_at: number;
}
export interface Invited extends Invitation {
  url: string;
  mailed: boolean;
}
export interface SiteSettings {
  only_admins_invite: boolean;
  public_boards: boolean;
}
export interface MailChoice {
  assigned: boolean;
  mentioned: boolean;
  commented: boolean;
  due: boolean;
  added: boolean;
}
export interface Notification {
  id: number;
  kind: keyof MailChoice;
  actor: string;
  author: Person | null;
  card_id: number | null;
  card: string | null;
  board_id: number | null;
  board: string | null;
  team_id: number | null;
  team: string | null;
  text: string | null;
  due: string | null;
  created_at: string;
  read: boolean;
}
export interface Notifications {
  notifications: Notification[];
  unread: number;
  more: boolean;
}
export interface Me {
  user: User;
  unread: number;
  /** The server can send mails. */
  mail: boolean;
  public_boards: boolean;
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
  /** Null for a board of one person. */
  team_id: number | null;
  team: string | null;
  role: Role;
  public: boolean;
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
  /** Null for the own labels of a person. */
  team_id: number | null;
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
  assignees: Person[];
  /** An event in Google Calendar decides about the title and the dates. */
  from_event: boolean;
  /** The address of this event, if it is in the calendar of this person. */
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
  /** The comment with this file. Null for a file of the card itself. */
  comment_id: number | null;
  name: string;
  mime: string;
  size: number;
  created_at: string;
}
export interface Comment {
  id: number;
  body: string;
  actor: string;
  author: Person | null;
  created_at: string;
  edited_at: string | null;
}
export interface Activity {
  id: number;
  actor: string;
  author: Person | null;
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
  watching: boolean;
  role: Role;
}
export interface CardPatch {
  title?: string;
  description?: string;
  start?: string;
  due?: string;
  done?: boolean;
  archived?: boolean;
  label_ids?: number[];
  assignee_ids?: number[];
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

/** What everybody on the internet sees of a board. */
export interface PublicFile {
  id: number;
  comment_id: number | null;
  name: string;
  mime: string;
  size: number;
}
export interface PublicCard extends Pick<Card, "id" | "title" | "start" | "due" | "done" | "has_description" | "checklist_done" | "checklist_total" | "comments" | "attachments"> {
  labels: Pick<Label, "id" | "name" | "color">[];
  /** Names. */
  assignees: string[];
  cover: PublicFile | null;
}
export interface PublicBoard extends Pick<Board, "name" | "color" | "style" | "dim"> {
  image: boolean;
  lists: { id: number; name: string; color: Color; cards: PublicCard[] }[];
}
export interface PublicDetails extends PublicCard {
  list: string;
  description: string;
  checklists: { id: number; name: string; items: { text: string; done: boolean }[] }[];
  files: PublicFile[];
  discussion: { id: number; body: string; author: string | null; created_at: string }[];
  history: { id: number; kind: string; data: Record<string, string | null>; author: string | null; created_at: string }[];
}
