import { toast } from "@cofob2/design-system-svelte";
import { upload } from "./api";
import { store } from "./store.svelte";
import type { Attachment } from "./types";

interface Upload {
  id: string;
  card: number;
  comment: number | null;
  file: File;
  progress: number;
  error?: string;
}

class Uploads {
  list = $state<Upload[]>([]);

  add(card: number, files: Iterable<File>, comment: number | null = null) {
    for (const file of files) void this.send(card, file, comment).catch(() => {});
  }

  /** Files that are on their way, and those that failed. */
  of(card: number, comment: number | null = null) {
    return this.list
      .filter((upload) => upload.card === card && upload.comment === comment)
      .map(({ id, file, progress, error }) => ({ id, name: file.name, size: file.size, ...(error ? { error } : { progress }) }));
  }

  /** Says at once that a file is too large, before the comment for it exists. */
  fits(file: File): boolean {
    if (file.size <= store.me.max_upload) return true;
    const limit = Math.round(store.me.max_upload / 1024 / 1024);
    toast({ title: `${file.name} is larger than ${limit} MB`, tone: "danger" });
    return false;
  }

  /** Uploads one file. A failed upload stays in the list, so that the person can try again. */
  async send(card: number, file: File, comment: number | null = null): Promise<Attachment> {
    if (!this.fits(file)) throw new Error("The file is too large");
    this.list.push({ id: crypto.randomUUID(), card, comment, file, progress: 0 });
    const entry = this.list.at(-1)!;
    try {
      const attachment = await upload(card, comment, file, (percent) => (entry.progress = percent));
      await store.refresh();
      this.remove(entry.id);
      return attachment;
    } catch (error) {
      entry.error = error instanceof Error ? error.message : "The upload failed";
      throw error;
    }
  }

  remove(id: string) {
    this.list = this.list.filter((entry) => entry.id !== id);
  }

  retry(id: string) {
    const entry = this.list.find((entry) => entry.id === id);
    this.remove(id);
    if (entry) this.add(entry.card, [entry.file], entry.comment);
  }
}

export const uploads = new Uploads();
