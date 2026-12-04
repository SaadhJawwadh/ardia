import type { SqlDatabase } from "../../lib/sqlDatabase.ts";
import { searchQuery } from "../page/pageMenu.ts";
import { RECENT_SEARCH_LIMIT } from "../search/sources.ts";
import { isSyncableUrl } from "../tabs/tabModels.ts";
import {
  deleteVisitsBefore,
  deleteVisitsEverywhere,
  deleteVisitsFor,
  deleteVisitsSince,
  distinctVisitUrls,
  insertVisit,
  maxVisitId,
  newestVisits,
  searchVisits,
  updateVisit,
  type Visit,
  type VisitTransition,
} from "../store/browserDatabase.ts";
import { summarizeVisits, SUMMARY_LIMIT, SUMMARY_SCAN, type HistoryRow } from "./historySummary.ts";

export type HistoryLogOptions = {
  summaryLimit?: number;
  summaryScan?: number;
};

export type HistoryLog = {
  revision(): number;
  searchesRevision(): number;
  subscribe(onChange: (url: string | null) => void): () => void;
  subscribeSearches(onChange: () => void): () => void;
  record(url: string, title: string, transition: VisitTransition, profileSyncId: string | null, at: number): Visit | null;
  amend(visit: Visit, patch: { url?: string; title?: string }): Visit;
  summary(limit?: number, scan?: number): HistoryRow[];
  search(text: string, limit?: number): Visit[];
  pruneBefore(cutoff: number): void;
  clear(since: number | null): void;
  removeVisits(urls: readonly string[], profileSyncId: string | null): void;
  forget(matches: (url: string) => boolean): number;
};

type SearchWindow = {
  signature: string;
  hasFloor: boolean;
  floorVisitedAt: number;
  visitSlack: number;
  urlSlack: number;
  aheadUrls: Set<string>;
};

function buildSearchWindow(visits: readonly Visit[], summaryLimit: number, summaryScan: number): SearchWindow {
  const firstByUrl = new Map<string, { rank: number; scanIndex: number; visitedAt: number }>();
  for (let index = 0; index < visits.length; index += 1) {
    const visit = visits[index]!;
    if (firstByUrl.has(visit.url) || firstByUrl.size >= summaryLimit) continue;
    firstByUrl.set(visit.url, { rank: firstByUrl.size, scanIndex: index, visitedAt: visit.visitedAt });
  }
  const seenQueries = new Set<string>();
  const queries: string[] = [];
  let oldest: { rank: number; scanIndex: number; visitedAt: number } | null = null;
  for (const [url, meta] of firstByUrl) {
    if (queries.length >= RECENT_SEARCH_LIMIT) break;
    const query = searchQuery(url);
    if (!query) continue;
    const key = query.toLowerCase();
    if (seenQueries.has(key)) continue;
    seenQueries.add(key);
    queries.push(query);
    oldest = meta;
  }
  const signature = JSON.stringify(queries);
  if (!oldest) {
    return { signature, hasFloor: false, floorVisitedAt: 0, visitSlack: 0, urlSlack: 0, aheadUrls: new Set() };
  }
  const aheadUrls = new Set<string>();
  for (const [url, meta] of firstByUrl) {
    if (meta.rank >= oldest.rank) break;
    aheadUrls.add(url);
  }
  return {
    signature,
    hasFloor: true,
    floorVisitedAt: oldest.visitedAt,
    visitSlack: summaryScan - 1 - oldest.scanIndex,
    urlSlack: summaryLimit - 1 - oldest.rank,
    aheadUrls,
  };
}

export function createHistoryLog(db: SqlDatabase, options: HistoryLogOptions = {}): HistoryLog {
  const defaultLimit = options.summaryLimit ?? SUMMARY_LIMIT;
  const defaultScan = options.summaryScan ?? SUMMARY_SCAN;
  let nextId = maxVisitId(db);
  let revision = 0;
  let searchRevision = 0;
  let cached: { revision: number; limit: number; scan: number; rows: HistoryRow[] } | null = null;
  let searchWindow: SearchWindow | null = null;
  const listeners = new Set<(url: string | null) => void>();
  const searchListeners = new Set<() => void>();

  const readSearchWindow = () => buildSearchWindow(newestVisits(db, defaultScan), defaultLimit, defaultScan);

  const ensureSearchWindow = () => {
    if (!searchWindow) searchWindow = readSearchWindow();
    return searchWindow;
  };

  const syncSearchWindow = () => {
    if (!searchWindow && !searchListeners.size) return;
    const previous = searchWindow?.signature ?? null;
    const next = readSearchWindow();
    searchWindow = next;
    if (previous !== null && next.signature !== previous) {
      searchRevision += 1;
      for (const listener of searchListeners) listener();
    }
  };

  const bump = (url: string | null) => {
    revision += 1;
    for (const listener of listeners) listener(url);
  };

  return {
    revision: () => revision,
    searchesRevision() {
      ensureSearchWindow();
      return searchRevision;
    },
    subscribe(onChange) {
      listeners.add(onChange);
      return () => {
        listeners.delete(onChange);
      };
    },
    subscribeSearches(onChange) {
      ensureSearchWindow();
      searchListeners.add(onChange);
      return () => {
        searchListeners.delete(onChange);
      };
    },
    record(url, title, transition, profileSyncId, at) {
      if (!isSyncableUrl(url)) return null;
      nextId += 1;
      const visit: Visit = { id: nextId, url, title, visitedAt: at, profileSyncId, transition };
      insertVisit(db, visit);
      if (searchWindow || searchListeners.size) {
        const current = ensureSearchWindow();
        if (searchQuery(url) !== null) {
          syncSearchWindow();
        } else if (current.hasFloor && at >= current.floorVisitedAt) {
          current.visitSlack -= 1;
          if (!current.aheadUrls.has(url)) {
            current.aheadUrls.add(url);
            current.urlSlack -= 1;
          }
          if (current.visitSlack < 0 || current.urlSlack < 0) syncSearchWindow();
        }
      }
      bump(url);
      return visit;
    },
    amend(visit, patch) {
      const amended: Visit = {
        ...visit,
        url: patch.url && isSyncableUrl(patch.url) ? patch.url : visit.url,
        title: patch.title ? patch.title : visit.title,
      };
      updateVisit(db, amended);
      if (amended.url !== visit.url) syncSearchWindow();
      bump(amended.url === visit.url ? amended.url : null);
      return amended;
    },
    summary(limit = defaultLimit, scan = defaultScan) {
      if (cached && cached.revision === revision && cached.limit === limit && cached.scan === scan) return cached.rows;
      const visits = newestVisits(db, scan);
      if (!searchWindow && limit === defaultLimit && scan === defaultScan) {
        searchWindow = buildSearchWindow(visits, defaultLimit, defaultScan);
      }
      const rows = summarizeVisits(visits, limit);
      cached = { revision, limit, scan, rows };
      return rows;
    },
    search(text, limit = 200) {
      const query = text.trim();
      return query ? searchVisits(db, query, limit) : newestVisits(db, limit);
    },
    pruneBefore(cutoff) {
      deleteVisitsBefore(db, cutoff);
      syncSearchWindow();
      bump(null);
    },
    clear(since) {
      deleteVisitsSince(db, since);
      syncSearchWindow();
      bump(null);
    },
    removeVisits(urls, profileSyncId) {
      if (!urls.length) return;
      deleteVisitsFor(db, urls, profileSyncId);
      syncSearchWindow();
      bump(null);
    },
    forget(matches) {
      const urls = distinctVisitUrls(db).filter(matches);
      if (!urls.length) return 0;
      deleteVisitsEverywhere(db, urls);
      syncSearchWindow();
      bump(null);
      return urls.length;
    },
  };
}
