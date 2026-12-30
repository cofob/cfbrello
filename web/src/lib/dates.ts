import { store } from "./store.svelte";

const locale = navigator.language;
const date = new Intl.DateTimeFormat("en", { month: "short", day: "numeric" });
const dateWithYear = new Intl.DateTimeFormat("en", { month: "short", day: "numeric", year: "numeric" });
const longDate = new Intl.DateTimeFormat("en", { weekday: "long", month: "long", day: "numeric" });
const hourCycle = new Intl.DateTimeFormat(locale, { hour: "numeric" }).resolvedOptions().hourCycle;

export function timeText(value: Date): string {
  const { clock } = store.me.preferences;
  const cycle = clock === "auto" ? hourCycle : clock === "h24" ? "h23" : "h12";
  return new Intl.DateTimeFormat("en", { hour: "numeric", minute: "2-digit", hourCycle: cycle }).format(value);
}

const regionalWeekStart = (() => {
  const region = new Intl.Locale(locale) as Intl.Locale & {
    getWeekInfo?: () => { firstDay: number };
    weekInfo?: { firstDay: number };
  };
  return (region.getWeekInfo?.() ?? region.weekInfo ?? { firstDay: 1 }).firstDay % 7;
})();

/** The first day of the week: 0 is Sunday. */
export const firstDayOfWeek = () => store.me.preferences.week_start ?? regionalWeekStart;

const pad = (value: number) => String(value).padStart(2, "0");
export const isoDate = (day: Date) => `${day.getFullYear()}-${pad(day.getMonth() + 1)}-${pad(day.getDate())}`;
export const today = () => isoDate(new Date());

export function addDays(day: string, count: number): string {
  const result = new Date(`${day}T12:00`);
  result.setDate(result.getDate() + count);
  return isoDate(result);
}

export const dayTitle = (day: string) => longDate.format(new Date(`${day}T12:00`));

/** A day that is over: "Today", "Yesterday", or its date. */
export function pastDay(day: string): string {
  const now = today();
  if (day === now) return "Today";
  if (day === addDays(now, -1)) return "Yesterday";
  return (day.slice(0, 4) === now.slice(0, 4) ? date : dateWithYear).format(new Date(`${day}T12:00`));
}

export function dueText(due: string): string {
  const [day = "", clock] = due.split("T");
  const now = today();
  const value = new Date(`${day}T${clock ?? "12:00"}`);
  const near = { [addDays(now, -1)]: "Yesterday", [now]: "Today", [addDays(now, 1)]: "Tomorrow" }[day];
  const text = near ?? (day.slice(0, 4) === now.slice(0, 4) ? date : dateWithYear).format(value);
  return clock ? `${text}, ${timeText(value)}` : text;
}

interface Period {
  start: string | null;
  due: string | null;
}

/** "Today, 10:00–12:00", or only the due date without a start. */
export function periodText({ start, due }: Period): string {
  if (!start || !due) return due ? dueText(due) : "";
  if (start.includes("T") && start.slice(0, 10) === due.slice(0, 10)) return `${dueText(start)}–${timeText(new Date(due))}`;
  return `${dueText(start)} – ${dueText(due)}`;
}

/** Whether a card has a part of its period on this day. */
export const isOn = ({ start, due }: Period, day: string) => due !== null && (start ?? due).slice(0, 10) <= day && due.slice(0, 10) >= day;

// Local times without a zone, so that a change of the clock does not change the length.
const minutes = (value: string) => Date.parse(`${value.slice(0, 10)}T${value.slice(11) || "00:00"}Z`) / 60_000;

export function addMinutes(value: string, count: number): string {
  return new Date((minutes(value) + count) * 60_000).toISOString().slice(0, 16);
}

/** The start moves with the due date, as on the server. */
export function movedStart({ start, due: old }: Period, due: string): string | null {
  if (!start || !old || !due || (due.includes("T") && !old.includes("T"))) return null;
  if (due.includes("T")) return addMinutes(due, minutes(start) - minutes(old));
  const day = addMinutes(due, minutes(start.slice(0, 10)) - minutes(old.slice(0, 10))).slice(0, 10);
  return day === due ? null : day;
}

export type DueState = "done" | "overdue" | "today" | "later";

export function dueState(due: string, done: boolean): DueState {
  if (done) return "done";
  const overdue = due.includes("T") ? new Date(due) < new Date() : due < today();
  if (overdue) return "overdue";
  return due.startsWith(today()) ? "today" : "later";
}
