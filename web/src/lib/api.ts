import type { Attachment, Image } from "./types";

export class ApiError extends Error {
  constructor(
    readonly status: number,
    message: string,
  ) {
    super(message);
  }
}

async function send<T>(method: string, path: string, body?: unknown): Promise<T> {
  const init: RequestInit = { method };
  if (body !== undefined) {
    init.body = JSON.stringify(body);
    init.headers = { "content-type": "application/json" };
  }
  let response: Response;
  try {
    response = await fetch(`/api${path}`, init);
  } catch {
    throw new ApiError(0, "No connection to the server");
  }
  if (!response.ok) throw new ApiError(response.status, errorText(await response.text(), response.status));
  return response.status === 204 ? (undefined as T) : response.json();
}

function errorText(text: string, status: number): string {
  try {
    return JSON.parse(text).error;
  } catch {
    return `The server answered with status ${status}`;
  }
}

export const api = {
  get: <T>(path: string) => send<T>("GET", path),
  post: <T = void>(path: string, body: unknown = {}) => send<T>("POST", path, body),
  put: <T = void>(path: string, body: unknown) => send<T>("PUT", path, body),
  patch: <T = void>(path: string, body: unknown) => send<T>("PATCH", path, body),
  delete: (path: string) => send<void>("DELETE", path),
};

/** Uploads a file. `fetch` cannot report the progress, so this uses XMLHttpRequest. */
function sendFile<T>(path: string, file: File, onProgress?: (percent: number) => void): Promise<T> {
  const { promise, resolve, reject } = Promise.withResolvers<T>();
  const request = new XMLHttpRequest();
  request.open("POST", `/api${path}?name=${encodeURIComponent(file.name)}`);
  request.upload.onprogress = (event) => onProgress?.(Math.round((event.loaded / event.total) * 100));
  request.onerror = () => reject(new ApiError(0, "The upload stopped"));
  request.onload = () => {
    if (request.status === 200) resolve(JSON.parse(request.responseText));
    else reject(new ApiError(request.status, errorText(request.responseText, request.status)));
  };
  request.send(file);
  return promise;
}

/** Without a comment, the file belongs to the card itself. */
export const upload = (card: number, comment: number | null, file: File, onProgress?: (percent: number) => void) =>
  sendFile<Attachment>(`/${comment === null ? `cards/${card}` : `comments/${comment}`}/attachments`, file, onProgress);
export const uploadImage = (file: File) => sendFile<Image>("/images", file);

export const fileUrl = ({ id, name }: Pick<Attachment, "id" | "name">) =>
  `/api/attachments/${id}/${encodeURIComponent(name)}`;
