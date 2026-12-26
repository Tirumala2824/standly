export type OpsFeedMode = "stub";

export type OpsFeedState = "idle" | "stub" | "disconnected";

export type OpsFeedRoute = "/" | "/calls" | "/review" | "/dependencies" | "/integrations";

export type OpsFeedEvent = {
  type: "heartbeat" | "refresh_hint";
  route: OpsFeedRoute;
  timestamp: string;
};

export type OpsFeedListener = (event: OpsFeedEvent) => void;

export type OpsFeedStubOptions = {
  route: OpsFeedRoute;
};

export type OpsFeedAdapter = {
  readonly mode: OpsFeedMode;
  readonly route: OpsFeedRoute;
  connect: () => void;
  disconnect: () => void;
  subscribe: (listener: OpsFeedListener) => () => void;
  getState: () => OpsFeedState;
};

/**
 * Typed client-side SSE feed adapter stub for operations views.
 *
 * Intentionally opens no EventSource/WebSocket connection and emits no
 * synthetic events. Keeps the subscription contract ready for a future
 * backend SSE stream while operations views rely on opt-in polling.
 */
export function createOpsFeedStub(options: OpsFeedStubOptions): OpsFeedAdapter {
  let state: OpsFeedState = "idle";
  const listeners = new Set<OpsFeedListener>();

  return {
    mode: "stub",
    route: options.route,
    connect() {
      state = "stub";
    },
    disconnect() {
      state = "disconnected";
      listeners.clear();
    },
    subscribe(listener: OpsFeedListener) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    getState() {
      return state;
    },
  };
}
