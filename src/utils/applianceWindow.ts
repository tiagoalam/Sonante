export interface ApplianceWindowApi {
  isFullscreen: () => Promise<boolean>;
  setFullscreen: (fullscreen: boolean) => Promise<void>;
}

export interface ApplianceFullscreenController {
  enter: () => Promise<void>;
  leave: () => Promise<void>;
  exit: () => Promise<void>;
  toggle: () => Promise<void>;
  sync: () => Promise<void>;
}

/**
 * Enter fullscreen for the lifetime of Appliance and restore the window's
 * previous fullscreen state when returning to Desktop. Calls are serialized
 * so a quick mode change cannot race the entry and restoration requests.
 */
export function createApplianceFullscreenController(
  windowApi: ApplianceWindowApi,
  onChange: (fullscreen: boolean) => void,
  onError: (error: unknown) => void,
): ApplianceFullscreenController {
  let active = true;
  let previousFullscreen: boolean | undefined;
  let pending: Promise<void> = Promise.resolve();

  const enqueue = (operation: () => Promise<void>): Promise<void> => {
    const result = pending.then(operation, operation);
    pending = result.then(() => undefined, () => undefined);
    return result.catch(error => { onError(error); });
  };

  return {
    enter: () => enqueue(async () => {
      const previous = await windowApi.isFullscreen();
      previousFullscreen = previous;
      if (!active) return;
      if (!previous) await windowApi.setFullscreen(true);
      if (active) onChange(await windowApi.isFullscreen());
    }),
    leave: () => {
      active = false;
      return enqueue(async () => {
        if (previousFullscreen === undefined) return;
        const restore = previousFullscreen;
        previousFullscreen = undefined;
        if (await windowApi.isFullscreen() !== restore) await windowApi.setFullscreen(restore);
      });
    },
    exit: () => enqueue(async () => {
      if (!active || !await windowApi.isFullscreen()) return;
      await windowApi.setFullscreen(false);
      if (active) onChange(await windowApi.isFullscreen());
    }),
    toggle: () => enqueue(async () => {
      const next = !(await windowApi.isFullscreen());
      await windowApi.setFullscreen(next);
      if (active) onChange(await windowApi.isFullscreen());
    }),
    sync: () => enqueue(async () => {
      if (active) onChange(await windowApi.isFullscreen());
    }),
  };
}
