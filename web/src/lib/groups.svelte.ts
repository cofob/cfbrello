import { store } from "./store.svelte";
import type { Board, Team } from "./types";

export interface BoardGroup {
  id: string;
  name: string;
  team: Team | null;
  boards: Board[];
}

/** The own boards, those of each team, and those of teams in which this person is only a guest. */
export function boardGroups(): BoardGroup[] {
  const teams = store.teams.map((team) => ({
    id: String(team.id),
    name: team.name,
    team,
    boards: store.boards.filter((board) => board.team_id === team.id),
  }));
  const guest = store.boards.filter(({ team_id }) => team_id !== null && !store.teams.some(({ id }) => id === team_id));
  const own = store.boards.filter(({ team_id }) => team_id === null);
  return [
    ...(own.length > 0 || teams.length === 0 ? [{ id: "own", name: "Only you", team: null, boards: own }] : []),
    ...teams,
    ...(guest.length > 0 ? [{ id: "guest", name: "Shared with you", team: null, boards: guest }] : []),
  ];
}
