import { toast } from "@cofob2/design-system-svelte";
import { api, ApiError } from "./api";
import { applyAppearance } from "./appearance";
import { movedStart } from "./dates";
import { transition } from "./motion.svelte";
import { boardOf, cardOf, go } from "./router.svelte";
import { sorts } from "./types";
import type { Board, BoardPatch, BoardWithLists, Card, CardDetails, CardPatch, Label, List, ListPatch, ListWithCards, Me, Person, Preferences, Team } from "./types";

export const INBOX = 1;

/** Puts a card into a list before another card, or at the end. */
export function placeCard(lists: ListWithCards[], id: number, listId: number, before: number | null): ListWithCards[] {
  const card = lists.flatMap((list) => list.cards).find((card) => card.id === id);
  if (!card || !lists.some((list) => list.id === listId)) return lists;
  return lists.map((list) => {
    const cards = list.cards.filter((card) => card.id !== id);
    if (list.id === listId) {
      const index = cards.findIndex((card) => card.id === before);
      cards.splice(index < 0 ? cards.length : index, 0, { ...card, list_id: listId });
    } else if (cards.length === list.cards.length) return list;
    return { ...list, cards };
  });
}

export function placeBefore<T extends { id: number }>(items: T[], id: number, before: number | null): T[] {
  const moved = items.find((item) => item.id === id);
  if (!moved) return items;
  const rest = items.filter((item) => item.id !== id);
  const index = rest.findIndex((item) => item.id === before);
  rest.splice(index < 0 ? rest.length : index, 0, moved);
  return rest;
}

class Store {
  status = $state<"loading" | "signed-out" | "ready" | "failed">("loading");
  online = $state(true);
  me = $state.raw<Me>({
    user: { id: 0, name: "", handle: "", email: null, admin: false, time_zone: null },
    unread: 0,
    mail: false,
    public_boards: true,
    mcp_url: "",
    max_upload: 0,
    revision: 0,
    preferences: {
      accent: null,
      density: "compact",
      corners: "normal",
      list_width: "normal",
      list_surface: "solid",
      hide_covers: false,
      hide_done: false,
      still: false,
      week_start: null,
      clock: "auto",
      start_page: "boards",
    },
  });
  boards = $state.raw<Board[]>([]);
  /** The own labels, and those of all teams. */
  labels = $state.raw<Label[]>([]);
  teams = $state.raw<Team[]>([]);
  /** Teams of other people that need a new administrator. Only administrators of the site see them. */
  lostTeams = $state.raw<Team[]>([]);
  /** Everybody whom this person meets in teams and on boards. */
  people = $state.raw<Person[]>([]);
  inbox = $state.raw<ListWithCards | null>(null);
  board = $state.raw<BoardWithLists | null>(null);
  card = $state.raw<CardDetails | null>(null);
  /** A card in the address that does not exist. */
  missing = $state<number | null>(null);
  /** Grows with each change on the server. Pages with their own data load it again. */
  revision = $state(0);

  /** What the address shows. */
  #boardId: number | null = null;
  #cardId: number | null = null;
  /** Changes that wait for the server. Until then, answers with older data must not replace the new state. */
  #busy = 0;
  #epoch = 0;
  #stale = false;
  #timer: ReturnType<typeof setTimeout> | undefined;
  #events: EventSource | undefined;
  #offline: ReturnType<typeof setTimeout> | undefined;
  /** The last change that this window knows. */
  #revision = 0;

  async start() {
    try {
      this.me = await this.#guard(api.get<Me>("/me"));
      this.#revision = this.me.revision;
      await this.#newPerson();
      this.#boardId = boardOf(location.pathname);
      this.#cardId = cardOf(location.search);
      await this.refresh();
      this.status = "ready";
      this.#listen();
    } catch (error) {
      if (!(error instanceof ApiError && error.status === 401)) this.status = "failed";
      if (!(error instanceof ApiError)) throw error;
    }
  }

  /** What the browser saved for another person is not for this one. */
  async #newPerson() {
    const { id, time_zone } = this.me.user;
    if (localStorage.getItem("user") !== String(id)) {
      if (localStorage.getItem("user") !== null) {
        await globalThis.caches?.delete("data");
        localStorage.removeItem("last-board");
      }
      localStorage.setItem("user", String(id));
    }
    // The server sorts cards by the days of this person.
    const zone = Intl.DateTimeFormat().resolvedOptions().timeZone;
    if (zone && zone !== time_zone) void api.put("/time-zone", { time_zone: zone }).catch(() => {});
  }

  /** Opens the stream of changes. The server sends first what happened after the last known change. */
  #listen() {
    this.pause();
    const events = new EventSource(`/api/events?after=${this.#revision}`);
    this.#events = events;
    events.onopen = () => {
      clearTimeout(this.#offline);
      this.online = true;
    };
    events.onerror = () => {
      // The server ends a stream sometimes, and the browser opens the next one at once.
      clearTimeout(this.#offline);
      this.#offline = setTimeout(() => {
        this.online = false;
        if (events.readyState === EventSource.CLOSED) this.#listen();
      }, 4000);
    };
    const changed = (event: MessageEvent) => {
      this.#revision = Number(event.lastEventId) || this.#revision;
      this.refreshSoon();
    };
    events.addEventListener("change", changed);
    events.addEventListener("reload", changed);
  }

  /** A window that nobody sees needs no stream. */
  pause() {
    clearTimeout(this.#offline);
    this.#events?.close();
    this.#events = undefined;
  }

  /** After a sleep, a phone can have a stream that is dead but looks open, so this always opens a new one. */
  resume() {
    if (this.status === "ready") this.#listen();
  }

  /** Several changes at once need only one refresh. */
  refreshSoon() {
    clearTimeout(this.#timer);
    this.#timer = setTimeout(() => void this.refresh().catch(() => {}), 60);
  }

  async refresh() {
    if (this.#busy > 0) {
      this.#stale = true;
      return;
    }
    const epoch = this.#epoch;
    const boardId = this.#boardId;
    const cardId = this.#cardId;
    const [me, boards, inbox, labels, teams, people, board, card] = await this.#guard(
      Promise.all([
        api.get<Me>("/me"),
        api.get<Board[]>("/boards"),
        api.get<ListWithCards>("/inbox"),
        api.get<Label[]>("/labels"),
        api.get<{ teams: Team[]; lost: Team[] }>("/teams"),
        api.get<Person[]>("/people"),
        boardId ? this.#optional(api.get<BoardWithLists>(`/boards/${boardId}`)) : null,
        cardId ? this.#optional(api.get<CardDetails>(`/cards/${cardId}`)) : null,
      ]),
    );
    if (epoch !== this.#epoch) {
      if (this.#busy === 0) this.refreshSoon();
      else this.#stale = true;
      return;
    }
    this.me = me;
    applyAppearance(me.preferences);
    this.boards = boards;
    this.inbox = inbox;
    this.labels = labels;
    this.teams = teams.teams;
    this.lostTeams = teams.lost;
    this.people = people;
    if (boardId === this.#boardId) this.board = board;
    if (cardId === this.#cardId) this.#showCard(card);
    this.revision++;
  }

  /** Something that the address names can be deleted. */
  async #optional<T>(request: Promise<T>): Promise<T | null> {
    try {
      return await request;
    } catch (error) {
      if (error instanceof ApiError && error.status === 404) return null;
      throw error;
    }
  }

  /** Loads what the person opens. Without a connection, only things that were open before are there. */
  async #open<T>(path: string): Promise<T | null> {
    try {
      return await this.#optional(this.#guard(api.get<T>(path)));
    } catch (error) {
      if (!(error instanceof ApiError)) throw error;
      if (error.status !== 401) toast({ title: error.message, tone: "danger" });
      return null;
    }
  }

  async #guard<T>(request: Promise<T>): Promise<T> {
    try {
      return await request;
    } catch (error) {
      if (error instanceof ApiError && error.status === 401) this.#signedOut();
      throw error;
    }
  }

  #signedOut() {
    this.pause();
    this.status = "signed-out";
    // The saved boards are private.
    void globalThis.caches?.delete("data");
  }

  async signOut() {
    await fetch("/auth/logout", { method: "POST" });
    this.#signedOut();
  }

  /**
   * Loads the board and the card of an address. The result shows them. After a short time it does not wait
   * anymore, and the data comes later.
   */
  async visit(boardId: number | null, cardId: number | null): Promise<() => void> {
    const { revision } = this;
    const request = Promise.all([
      boardId === null || boardId === this.board?.id ? null : this.#open<BoardWithLists>(`/boards/${boardId}`),
      cardId === null || cardId === this.card?.id ? null : this.#open<CardDetails>(`/cards/${cardId}`),
    ]);
    const show = ([board, card]: [BoardWithLists | null, CardDetails | null]) => {
      if (boardId !== this.#boardId || cardId !== this.#cardId) return;
      if (boardId !== this.board?.id) this.board = board;
      if (cardId !== this.card?.id) this.#showCard(card);
      if (revision !== this.revision) this.refreshSoon();
    };
    const loaded = await Promise.race([request, new Promise<null>((resolve) => setTimeout(resolve, 400, null))]);
    return () => {
      [this.#boardId, this.#cardId] = [boardId, cardId];
      if (loaded) return show(loaded);
      if (boardId !== this.board?.id) this.board = null;
      if (cardId !== this.card?.id) this.card = null;
      // If only the card is late, the page around it stays still.
      const kind = boardId === this.board?.id || boardId === null ? "card" : "fade";
      void request.then((late) => transition(() => show(late), { kind }));
    };
  }

  #showCard(card: CardDetails | null) {
    this.card = card;
    this.missing = card ? null : this.#cardId;
  }

  /** Holds refreshes, for example while a person drags a card. Returns the function that ends it. */
  hold(): () => void {
    this.#busy++;
    this.#epoch++;
    return () => {
      this.#busy--;
      if (this.#busy === 0 && this.#stale) {
        this.#stale = false;
        this.refreshSoon();
      }
    };
  }

  /** Shows a change at once and sends it. An error brings the old state back and tells the person. */
  async change<T>(request: () => Promise<T>, optimistic?: () => void): Promise<T | undefined> {
    const release = this.hold();
    optimistic?.();
    // The answer of the server is the truth, also if it is the same.
    this.#stale = true;
    try {
      return await this.#guard(request());
    } catch (error) {
      toast({ title: error instanceof Error ? error.message : "Something went wrong", tone: "danger" });
      return undefined;
    } finally {
      release();
    }
  }

  /** The Inbox and the lists of the open board. */
  get lists(): ListWithCards[] {
    return [...(this.inbox ? [this.inbox] : []), ...(this.board?.lists ?? [])];
  }

  #setLists(lists: ListWithCards[]) {
    this.inbox = lists.find((list) => list.id === INBOX) ?? this.inbox;
    if (this.board) this.board = { ...this.board, lists: lists.filter((list) => list.id !== INBOX) };
  }

  #editCard(id: number, edit: (card: Card) => Card | null) {
    this.#setLists(
      this.lists.map((list) => ({
        ...list,
        cards: list.cards.flatMap((card) => (card.id === id ? (edit(card) ?? []) : card)),
      })),
    );
  }

  async moveCard(id: number, listId: number, before: number | null) {
    const list = this.lists.find((list) => list.id === listId);
    if (list && list.sort_cards !== "manual" && list.cards.some((card) => card.id === id)) {
      toast({ title: `"${list.name}" sorts its cards`, description: `${sorts[list.sort_cards]}. You can change this in its menu.` });
      return;
    }
    return this.change(
      () => api.post(`/cards/${id}/move`, { list_id: listId, before }),
      () => this.#setLists(placeCard(this.lists, id, listId, before)),
    );
  }

  moveList(id: number, before: number | null) {
    return this.change(
      () => api.post(`/lists/${id}/move`, { before }),
      () => {
        if (this.board) this.board = { ...this.board, lists: placeBefore(this.board.lists, id, before) };
      },
    );
  }

  updateList(id: number, patch: ListPatch) {
    return this.change(() => api.patch<List>(`/lists/${id}`, patch));
  }

  createCard(listId: number, title: string, fields: { description?: string; top?: boolean } = {}) {
    return this.change(() => api.post<Card>("/cards", { list_id: listId, title, ...fields }));
  }

  updateCard(id: number, patch: CardPatch) {
    const { label_ids, assignee_ids, description, archived, start, due, cover, ...same } = patch;
    const labels = label_ids && this.labels.filter((label) => label_ids.includes(label.id));
    const assignees = assignee_ids && this.people.filter((person) => assignee_ids.includes(person.id));
    const changes: Partial<Card> = {
      ...same,
      ...(assignees && { assignees }),
      ...(due !== undefined && { due: due || null }),
      ...(start !== undefined && { start: start || null }),
      ...(cover !== undefined && { cover: cover || null }),
      ...(labels && { labels }),
      ...(description !== undefined && { has_description: description !== "" }),
    };
    return this.change(
      () => api.patch(`/cards/${id}`, patch),
      () => {
        const moved = (card: Card) => due !== undefined && start === undefined && due !== (card.due ?? "") && { start: movedStart(card, due) };
        this.#editCard(id, (card) => (archived ? null : { ...card, ...changes, ...moved(card) }));
        if (this.card?.id === id)
          this.card = {
            ...this.card,
            ...changes,
            ...moved(this.card),
            ...(description !== undefined && { description }),
            ...(archived !== undefined && { archived }),
          };
      },
    );
  }

  updateBoard(id: number, patch: BoardPatch) {
    const { image_id, ...same } = patch;
    // As on the server, a new style removes the image.
    const image = image_id !== undefined ? { image_id } : patch.style ? { image_id: null } : {};
    const edit = <T extends Board>(board: T): T => (board.id === id ? { ...board, ...same, ...image } : board);
    return this.change(
      () => api.patch<Board>(`/boards/${id}`, patch),
      () => {
        this.boards = this.boards.map(edit);
        if (this.board) this.board = edit(this.board);
      },
    );
  }

  setPreferences(patch: Partial<Preferences>) {
    const preferences = { ...this.me.preferences, ...patch };
    return this.change(
      () => api.put("/preferences", preferences),
      () => {
        this.me = { ...this.me, preferences };
        applyAppearance(preferences);
      },
    );
  }

  async archiveBoard({ id, name }: Board) {
    await this.updateBoard(id, { archived: true });
    if (boardOf(location.pathname) === id) go("/");
    toast({
      title: "Board archived",
      description: name,
      action: { label: "Undo", onClick: () => void this.updateBoard(id, { archived: false }) },
    });
  }

  async archiveCard(card: Card) {
    await this.updateCard(card.id, { archived: true });
    toast({
      title: "Card archived",
      description: card.title,
      action: { label: "Undo", onClick: () => void this.updateCard(card.id, { archived: false }) },
    });
  }
}

export const store = new Store();
