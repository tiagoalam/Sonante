/** One floating notice for queue additions, shared by every screen that uses the queue menu.
 *  A success goes away by itself; a failure stays until the user closes it. */
export type QueueNoticeError = "failed" | "uncertain" | "persistence" | "receiver";
export interface QueueNoticeState { added: { count: number } | null; error: QueueNoticeError | null }

export const QUEUE_NOTICE_SUCCESS_MS = 4000;
let state: QueueNoticeState = { added: null, error: null };
let expiry: ReturnType<typeof setTimeout> | undefined;
const listeners = new Set<() => void>();

const publish = (next: QueueNoticeState) => { state = next; listeners.forEach(listener => listener()); };

export const queueNotice = {
  snapshot: () => state,
  subscribe(listener: () => void) { listeners.add(listener); return () => { listeners.delete(listener); }; },
  added(count: number) {
    clearTimeout(expiry);
    publish({ ...state, added: { count } });
    expiry = setTimeout(() => publish({ ...state, added: null }), QUEUE_NOTICE_SUCCESS_MS);
  },
  failed(error: QueueNoticeError) { publish({ ...state, error }); },
  dismiss() { publish({ ...state, error: null }); },
  reset() { clearTimeout(expiry); publish({ added: null, error: null }); },
};
