// Classification of a failed transport control and the announcement used by
// the keyboard shortcut, which has no control of its own to show the message.
export const QUEUE_EMPTY_EVENT = "sonante:queue-empty";

export type ControlFailureKind = "queue-empty" | "failed";

export function controlFailureKind(error: unknown): ControlFailureKind {
  return error === "PLAYBACK_QUEUE_EMPTY" ? "queue-empty" : "failed";
}

// An empty queue is not an error: tell the player bar to show its message.
// Any other failure keeps being logged.
export function reportShortcutFailure<Operation extends string>(
  operation: Operation,
  error: unknown,
  log: (operation: Operation, error: unknown) => void,
  target: { dispatchEvent(event: Event): boolean } = window,
): void {
  if (controlFailureKind(error) === "queue-empty") {
    target.dispatchEvent(new Event(QUEUE_EMPTY_EVENT));
    return;
  }
  log(operation, error);
}
