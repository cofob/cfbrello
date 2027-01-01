import { dueText } from "./dates";

interface Entry {
  kind: string;
  data: Record<string, string | null>;
}

/** What happened, as the end of a sentence that starts with a name. */
export const describe = (entry: Entry) => text(entry) + (entry.data.rule ? ` (automation of ${entry.data.rule})` : "");

function text({ kind, data }: Entry): string {
  if (kind === "due_changed") return data.to ? `set the due date to ${dueText(data.to)}` : "removed the due date";
  if (kind === "labels_changed") return data.to ? `set the labels to ${data.to}` : "removed the labels";
  if (kind === "assigned") return data.to ? `gave the card to ${data.to}` : `took the card from ${data.from}`;
  // A public board does not tell the names of private places.
  const from = data.from ? ` from ${data.from}` : "";
  const texts: Record<string, string> = {
    created: data.list ? `added the card to ${data.list}` : "added the card",
    renamed: `renamed the card from "${data.from}"`,
    described: "changed the description",
    moved: `moved the card${from}${data.to ? ` to ${data.to}` : ""}`,
    done: "marked the card as done",
    reopened: "opened the card again",
    archived: "archived the card",
    restored: "restored the card",
    checklist_added: `added the checklist ${data.name}`,
    checklist_deleted: `deleted the checklist ${data.name}`,
    item_checked: `completed ${data.text}`,
    item_unchecked: `opened ${data.text} again`,
    attachment_added: `attached ${data.name}`,
    attachment_deleted: `deleted the file ${data.name}`,
  };
  return texts[kind] ?? kind;
}
