type BusyRef = { current: boolean };

/** Release local controls as soon as the route IPC settles; refreshes are advisory. */
export function finishAudioModeRequest(
  busyRef: BusyRef,
  clearRequest: () => void,
  refreshers: Array<() => void | Promise<unknown>>,
): void {
  busyRef.current = false;
  clearRequest();
  for (const refresh of refreshers) {
    void Promise.resolve().then(refresh).catch(() => {});
  }
}
