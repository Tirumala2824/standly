"use client";

import { useCallback, useEffect, useMemo, useState } from "react";

export type LiveStreamStatus = "standby" | "connecting" | "live" | "error";

export type LiveSeriesStreamOptions<T> = {
  /** Initial server-fetched records to bucket and render. */
  initialItems: T[];
  /** Optional future SSE endpoint path (unused while disconnected by default). */
  streamUrl?: string;
  /**
   * Disconnected by default so no network connection is opened unless explicitly
   * enabled when a streaming endpoint is available.
   */
  enabled?: boolean;
  /** Optional parser for incoming SSE message payloads. */
  parseEvent?: (raw: string) => T | null;
};

export type LiveSeriesStreamResult<T> = {
  items: T[];
  status: LiveStreamStatus;
  /** Appends a newly received record into client bucket state. */
  appendItem: (item: T) => void;
};

/**
 * Disconnected-by-default SSE append hook stub.
 *
 * Keeps server-fetched `TimelineEvent[]` or `CallRecord[]` records in sync and
 * exposes an `appendItem` callback + optional `EventSource` wiring so future
 * streaming feeds can push new timestamped items directly into client bucket
 * state without opening live network connections today.
 */
export function useLiveSeriesStreamStub<T>({
  initialItems,
  streamUrl,
  enabled = false,
  parseEvent,
}: LiveSeriesStreamOptions<T>): LiveSeriesStreamResult<T> {
  const [appended, setAppended] = useState<T[]>([]);
  const [status, setStatus] = useState<LiveStreamStatus>("standby");

  const appendItem = useCallback((item: T) => {
    setAppended((prev) => [...prev, item]);
  }, []);

  useEffect(() => {
    if (!enabled || !streamUrl || typeof EventSource === "undefined") {
      return;
    }

    const source = new EventSource(streamUrl);
    source.onopen = () => setStatus("live");
    source.onmessage = (event: MessageEvent<string>) => {
      if (!parseEvent) return;
      const next = parseEvent(event.data);
      if (next !== null) {
        appendItem(next);
      }
    };
    source.onerror = () => setStatus("error");

    return () => {
      source.close();
    };
  }, [enabled, streamUrl, parseEvent, appendItem]);

  const items = useMemo(
    () => (appended.length > 0 ? [...initialItems, ...appended] : initialItems),
    [initialItems, appended],
  );

  return {
    items,
    status: enabled && streamUrl ? status : "standby",
    appendItem,
  };
}
