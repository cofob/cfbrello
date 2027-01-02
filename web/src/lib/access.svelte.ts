import { SvelteMap } from "svelte/reactivity";
import { api, ApiError } from "./api";
import { store } from "./store.svelte";
import type { Access, BoardMember, Label, Person, Role } from "./types";

const rank: Record<Role, number> = { viewer: 1, commenter: 2, editor: 3, admin: 4 };
export const atLeast = (role: Role, wanted: Role) => rank[role] >= rank[wanted];

/** What this person can do on a board. Null is the own Inbox. An unknown board is not there anymore. */
export function can(board: number | null, wanted: Role): boolean {
  if (board === null) return true;
  const known = store.board?.id === board ? store.board : store.boards.find(({ id }) => id === board);
  return known !== undefined && atLeast(known.role, wanted);
}

/** The team that decides about the labels of a board. Null is this person. */
export const teamOfBoard = (board: number | null) => store.boards.find(({ id }) => id === board)?.team_id ?? null;

/** Labels for the cards of a board. Each team has its own ones. */
export function labelsFor(board: number | null): Label[] {
  const team = teamOfBoard(board);
  return store.labels.filter((label) => label.team_id === team);
}

/** Guests use the labels of a team, but only its members change them. */
export const canMakeLabels = (board: number | null) => {
  const team = teamOfBoard(board);
  return team === null || store.teams.some(({ id }) => id === team);
};

/** The people of the boards that this window asked for. */
class BoardPeople {
  #boards = new SvelteMap<number, BoardMember[]>();

  get = (board: number | null): BoardMember[] => (board === null ? [] : (this.#boards.get(board) ?? []));

  async load(board: number | null): Promise<BoardMember[]> {
    // Nobody else sees the Inbox or a board of one person.
    if (board === null || teamOfBoard(board) === null) return [];
    try {
      const { members } = await api.get<Access>(`/boards/${board}/access`);
      if (JSON.stringify(members) !== JSON.stringify(this.#boards.get(board))) this.#boards.set(board, members);
      return members;
    } catch (error) {
      if (!(error instanceof ApiError)) throw error;
      return this.get(board);
    }
  }
}
export const boardPeople = new BoardPeople();

/** Sorted so that this person comes first. */
export const meFirst = <T extends Person>(people: T[]): T[] =>
  [...people].sort((a, b) => Number(b.id === store.me.user.id) - Number(a.id === store.me.user.id));

/** The name of somebody in a history: a person, or a program that works for a person. */
export function nameOf({ actor, author }: { actor: string; author: Person | null }): string {
  const person = author && (author.id === store.me.user.id ? "You" : author.name);
  if (actor === "auto") return "Automation";
  const program = actor === "google" ? "Google" : actor.startsWith("mcp:") ? actor.slice(4) : null;
  if (program) return person && person !== "You" ? `${program} for ${person}` : program;
  return person ?? (actor === "ui" ? "You" : actor.replace(/^@/, ""));
}
