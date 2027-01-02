import { api, ApiError } from "./api";
import { addDays, dueState, today } from "./dates";
import type { GoogleEvent, LocatedCard } from "./types";

/** The planner keeps its state, so a return to the page needs no loading. */
class Planner {
  day = $state(today());
  month = $state(today().slice(0, 7));
  cards = $state.raw<LocatedCard[]>([]);
  overdue = $state.raw<LocatedCard[]>([]);
  events = $state.raw<GoogleEvent[]>([]);
  loaded = false;
  /** Without cards of teams that only other people work on. */
  own = $state(localStorage.getItem("planner") !== "all");
  #turn = 0;

  /** The grid also shows some days of the next months. */
  get #range() {
    return `from=${addDays(`${this.month}-01`, -7)}&to=${addDays(`${this.month}-28`, 14)}`;
  }

  /** Google can be slow or not connected, so the cards do not wait for it. */
  async loadEvents() {
    const range = this.#range;
    try {
      const events = await api.get<GoogleEvent[]>(`/google/events?${range}`);
      if (range === this.#range) this.events = events;
    } catch (error) {
      if (!(error instanceof ApiError)) throw error;
    }
  }

  async load() {
    const turn = ++this.#turn;
    try {
      const [cards, old] = await Promise.all([
        api.get<LocatedCard[]>(`/due?${this.#range}&done=true&own=${this.own}`),
        api.get<LocatedCard[]>(`/due?to=${today()}&own=${this.own}`),
      ]);
      if (turn !== this.#turn) return;
      this.cards = cards;
      this.overdue = old.filter((card) => dueState(card.due!, card.done) === "overdue");
      this.loaded = true;
    } catch (error) {
      if (!(error instanceof ApiError)) throw error;
    }
  }
}

export const planner = new Planner();
