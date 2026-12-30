import { toast } from "@cofob2/design-system-svelte";
import { upload } from "./api";
import { store } from "./store.svelte";
import type { Attachment } from "./types";

interface Upload {
  id: string;
  card: number;
  file: File;
  progress: number;
  error?: string;
}

class Uploads {
  list = $state<Upload[]>([]);

  add(card: number, files: Iterable<File>) {
    for (const file of files) void this.send(card, file).catch(() => {});
  }

  /** Uploads one file. A failed upload stays in the list, so that the person can try again. */
  async send(card: number, file: File): Promise<Attachment> {
    if (file.size > store.me.max_upload) {
      const limit = Math.round(store.me.max_upload / 1024 / 1024);
      toast({ title: `${file.name} is larger than ${limit} MB`, tone: "danger" });
      throw new Error("The file is too large");
    }
    this.list.push({ id: crypto.randomUUID(), card, file, progress: 0 });
    const entry = this.list.at(-1)!;
    try {
      const attachment = await upload(card, file, (percent) => (entry.progress = percent));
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
    if (entry) this.add(entry.card, [entry.file]);
  }
}

export const uploads = new Uploads();
