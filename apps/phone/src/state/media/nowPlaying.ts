import type { PageMediaEvent } from "@ardia/phone-native";

export type PlayingMedia = {
  pageId: string;
  state: "playing" | "paused";
  isPrivate: boolean;
  hasVideo: boolean;
  title: string;
  artist: string;
  artworkUrl: string | null;
  duration: number | null;
  position: number;
  rate: number;
  at: number;
  startedAt: number;
  canPrevious: boolean;
  canNext: boolean;
  canPictureInPicture: boolean;
  inPictureInPicture: boolean;
};

export type MediaShelf = Readonly<Record<string, PlayingMedia>>;

export type Sessions = Readonly<Record<string, number>>;

const finiteOr = (value: unknown, fallback: number) => (typeof value === "number" && Number.isFinite(value) ? value : fallback);

const textOf = (value: unknown, longest = 200) => (typeof value === "string" ? value.slice(0, longest) : "");

export function mediaFromEvent(event: PageMediaEvent): PlayingMedia | null {
  if (event.state !== "playing" && event.state !== "paused") return null;
  const duration = typeof event.duration === "number" && Number.isFinite(event.duration) && event.duration > 0 ? event.duration : null;
  const rawPosition = Math.max(0, finiteOr(event.position, 0));
  return {
    pageId: event.pageId,
    state: event.state,
    isPrivate: event.isPrivate === true,
    hasVideo: event.hasVideo === true,
    title: textOf(event.title),
    artist: textOf(event.artist),
    artworkUrl: typeof event.artworkUrl === "string" && event.artworkUrl.startsWith("https://") ? event.artworkUrl : null,
    duration,
    position: duration === null ? rawPosition : Math.min(rawPosition, duration),
    rate: Math.max(0, finiteOr(event.rate, 1)),
    at: finiteOr(event.at, 0),
    startedAt: finiteOr(event.startedAt, 0),
    canPrevious: event.canPrevious === true,
    canNext: event.canNext === true,
    canPictureInPicture: event.canPictureInPicture === true,
    inPictureInPicture: event.inPictureInPicture === true,
  };
}

export function sessionsAfter(sessions: Sessions, event: PageMediaEvent): Sessions {
  const kept = sessions[event.pageId];
  if (kept === undefined || mediaFromEvent(event)?.startedAt === kept) return sessions;
  const { [event.pageId]: _ended, ...rest } = sessions;
  return rest;
}

export function withSession(sessions: Sessions, media: PlayingMedia): Sessions {
  return sessions[media.pageId] === media.startedAt ? sessions : { ...sessions, [media.pageId]: media.startedAt };
}

export function shelve(shelf: MediaShelf, event: PageMediaEvent): MediaShelf {
  const media = mediaFromEvent(event);
  if (media) return { ...shelf, [event.pageId]: media };
  if (!shelf[event.pageId]) return shelf;
  const { [event.pageId]: _gone, ...rest } = shelf;
  return rest;
}

export function frontMedia(shelf: MediaShelf, belongs: (media: PlayingMedia) => boolean = () => true): PlayingMedia | null {
  let front: PlayingMedia | null = null;
  for (const media of Object.values(shelf)) {
    if (!belongs(media)) continue;
    if (!front || media.startedAt > front.startedAt || (media.startedAt === front.startedAt && media.state === "playing" && front.state !== "playing")) front = media;
  }
  return front;
}

export const frontMediaOnSide = (shelf: MediaShelf, incognito: boolean, belongs: (media: PlayingMedia) => boolean = () => true) => frontMedia(shelf, (media) => media.isPrivate === incognito && belongs(media));

export type MiniPlayerScene = {
  enabled: boolean;
  selectedId: string | null;
  covered: boolean;
  incognito: boolean;
  tabExists: boolean;
  dismissed: Sessions;
};

export function miniPlayerShows(media: PlayingMedia | null, scene: MiniPlayerScene): boolean {
  if (!media || !scene.enabled || scene.covered || !scene.tabExists) return false;
  if (media.isPrivate !== scene.incognito) return false;
  if (scene.selectedId === media.pageId) return false;
  if (scene.dismissed[media.pageId] === media.startedAt) return false;
  return true;
}

export type SkipControl = { kind: "track"; command: "previous" | "next" } | { kind: "seconds"; seconds: number };

export function skipControls(media: Pick<PlayingMedia, "canPrevious" | "canNext" | "duration">, seconds: number): { back: SkipControl | null; forward: SkipControl | null } {
  const seeks = media.duration !== null;
  return {
    back: media.canPrevious ? { kind: "track", command: "previous" } : seeks ? { kind: "seconds", seconds: -seconds } : null,
    forward: media.canNext ? { kind: "track", command: "next" } : seeks ? { kind: "seconds", seconds } : null,
  };
}

export function positionAt(media: Pick<PlayingMedia, "state" | "position" | "rate" | "at" | "duration">, now: number): number {
  const moved = media.state === "playing" ? Math.max(0, (now - media.at) / 1000) * media.rate : 0;
  const position = Math.max(0, media.position + moved);
  return media.duration === null ? position : Math.min(position, media.duration);
}

export function withOptimisticState(media: PlayingMedia, state: "playing" | "paused", now: number): PlayingMedia {
  if (media.state === state) return media;
  return { ...media, state, position: positionAt(media, now), at: now };
}

export function withOptimisticSkip(media: PlayingMedia, seconds: number, now: number): PlayingMedia {
  const raw = Math.max(0, positionAt(media, now) + seconds);
  const position = media.duration === null ? raw : Math.min(raw, media.duration);
  return { ...media, position, at: now };
}

const TITLE_SEPARATOR = "[\\s\\-\u2013\u2014:|\u00b7\u2022]";
const LEADING_SEPARATORS = new RegExp(`^${TITLE_SEPARATOR}+`);
const TRAILING_SEPARATORS = new RegExp(`${TITLE_SEPARATOR}+$`);
const SEPARATOR_AT_START = new RegExp(`^${TITLE_SEPARATOR}`);
const SEPARATOR_AT_END = new RegExp(`${TITLE_SEPARATOR}$`);

const sameText = (a: string, b: string) => a.localeCompare(b, undefined, { sensitivity: "accent" }) === 0;

export function titleWithoutArtist(title: string, artist: string): string {
  if (!artist || title.length <= artist.length) return title;
  const head = title.slice(0, artist.length);
  const afterHead = title.slice(artist.length);
  if (sameText(head, artist) && SEPARATOR_AT_START.test(afterHead)) {
    const rest = afterHead.replace(LEADING_SEPARATORS, "").trim();
    if (rest) return rest;
  }
  const tail = title.slice(title.length - artist.length);
  const beforeTail = title.slice(0, title.length - artist.length);
  if (sameText(tail, artist) && SEPARATOR_AT_END.test(beforeTail)) {
    const rest = beforeTail.replace(TRAILING_SEPARATORS, "").trim();
    if (rest) return rest;
  }
  return title;
}

export function miniPlayerLines(media: Pick<PlayingMedia, "title" | "artist">, tabTitle: string, host: string): { title: string; detail: string } {
  const artist = media.artist.trim();
  const full = media.title.trim() || tabTitle.trim() || host;
  const title = titleWithoutArtist(full, artist);
  const detail = artist && !sameText(artist, title) ? artist : host;
  return { title, detail: sameText(detail, title) ? "" : detail };
}

export const MINI_PLAYER_TARGET = 44;

export type ControlSet = { back: boolean; forward: boolean; pictureInPicture: boolean };

export function controlsThatFit(plateWidth: number, fontScale: number, offered: ControlSet): ControlSet {
  const titleRoom = 96 * Math.min(Math.max(fontScale, 1), 1.35);
  const lead = 8 + 40 + 10 + titleRoom + 4 + 6;
  const shown = { ...offered };
  const needs = () => lead + MINI_PLAYER_TARGET * (2 + Number(shown.back) + Number(shown.forward) + Number(shown.pictureInPicture));
  if (needs() > plateWidth && shown.back) shown.back = false;
  if (needs() > plateWidth && shown.forward) shown.forward = false;
  if (needs() > plateWidth && shown.pictureInPicture) shown.pictureInPicture = false;
  return shown;
}

export type PendingState = { state?: "playing" | "paused"; position?: number; at?: number; until: number };

export function withPending(shelf: MediaShelf, pending: Readonly<Record<string, PendingState>>, now: number): MediaShelf {
  let next: Record<string, PlayingMedia> | null = null;
  for (const [pageId, hold] of Object.entries(pending)) {
    const media = shelf[pageId];
    if (!media || hold.until <= now) continue;
    let updated = hold.state !== undefined ? withOptimisticState(media, hold.state, now) : media;
    if (hold.position !== undefined && Number.isFinite(hold.position)) {
      const clamped = Math.max(0, updated.duration === null ? hold.position : Math.min(hold.position, updated.duration));
      const at = hold.at !== undefined && Number.isFinite(hold.at) ? hold.at : now;
      if (clamped !== updated.position || at !== updated.at) updated = { ...updated, position: clamped, at };
    }
    if (updated === media) continue;
    next ??= { ...shelf };
    next[pageId] = updated;
  }
  return next ?? shelf;
}

export function pruneMediaRecords<T>(records: Readonly<Record<string, T>>, liveIds: ReadonlySet<string>): Readonly<Record<string, T>> {
  let next: Record<string, T> | null = null;
  for (const id of Object.keys(records)) {
    if (liveIds.has(id)) continue;
    next ??= { ...records };
    delete next[id];
  }
  return next ?? records;
}
