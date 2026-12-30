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

export type DueState = "done" | "overdue" | "today" | "later";

export function dueState(due: string, done: boolean): DueState {
  if (done) return "done";
  const overdue = due.includes("T") ? new Date(due) < new Date() : due < today();
  if (overdue) return "overdue";
  return due.startsWith(today()) ? "today" : "later";
}
