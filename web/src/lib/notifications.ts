import { nameOf } from "./access.svelte";
import { api } from "./api";
import { dueText } from "./dates";
import { store } from "./store.svelte";
import type { MailChoice, Notification } from "./types";

export const kinds: Record<keyof MailChoice, string> = {
  assigned: "Somebody gives me a card",
  mentioned: "Somebody mentions me",
  commented: "New comments on cards that I watch",
  due: "My card is due tomorrow",
  added: "I come to a team or a board",
};

export function sentence(notification: Notification): string {
  const { kind, card, team, board, due } = notification;
  const who = nameOf(notification);
  if (kind === "assigned") return `${who} gave you "${card}"`;
  if (kind === "mentioned") return `${who} mentioned you in "${card}"`;
  if (kind === "commented") return `${who} commented on "${card}"`;
  if (kind === "due") return `"${card}" is due ${due ? dueText(due) : "tomorrow"}`;
  return team ? `${who} added you to the team "${team}"` : `${who} added you to the board "${board}"`;
}

export function addressOf({ card_id, board_id, team_id }: Notification): string {
  if (card_id) return `${board_id ? `/b/${board_id}` : "/inbox"}?card=${card_id}`;
  if (board_id) return `/b/${board_id}`;
  return team_id ? `/team/${team_id}` : "/";
}

/** Marks some notifications, those of one card, or all of them as read. */
export const markRead = (which: { ids?: number[]; card_id?: number }) =>
  store.change(() => api.post("/notifications/read", which));
