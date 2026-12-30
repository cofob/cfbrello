import { api, ApiError } from "./api";
import { addDays, dueState, today } from "./dates";
import type { LocatedCard } from "./types";

/** The planner keeps its state, so a return to the page needs no loading. */
class Planner {
  day = $state(today());
  month = $state(today().slice(0, 7));
  cards = $state.raw<LocatedCard[]>([]);
  overdue = $state.raw<LocatedCard[]>([]);
  loaded = false;
  #turn = 0;

  async load() {
    const turn = ++this.#turn;
    // The grid also shows some days of the next months.
    const range = `from=${addDays(`${this.month}-01`, -7)}&to=${addDays(`${this.month}-28`, 14)}&done=true`;
    try {
      const [cards, old] = await Promise.all([
        api.get<LocatedCard[]>(`/due?${range}`),
        api.get<LocatedCard[]>(`/due?to=${today()}`),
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
