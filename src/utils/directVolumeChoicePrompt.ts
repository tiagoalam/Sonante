type Listener = () => void;
type Resolver = (confirmed: boolean) => void;

export interface DirectVolumeChoicePromptState { open: boolean; consent: boolean; resume: boolean }
type Request = { consent: boolean; resume: boolean };
type Pending = { resolve: Resolver; request: Request };
const consentOnly: Request = { consent: true, resume: false };

let snapshot: DirectVolumeChoicePromptState = { open: false, ...consentOnly };
let active: Pending | null = null;
const queued: Pending[] = [];
const listeners = new Set<Listener>();

export function getDirectVolumeChoicePromptSnapshot(): DirectVolumeChoicePromptState { return snapshot; }
export function subscribeDirectVolumeChoicePrompt(listener: Listener): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
    if (!listeners.size) cancelPendingWithoutPresenter();
  };
}

function publish(open: boolean) {
  snapshot = { open, ...(active?.request ?? consentOnly) };
  listeners.forEach(listener => listener());
}

function activateNext() {
  if (active) return;
  if (!listeners.size) {
    cancelPendingWithoutPresenter();
    return;
  }
  active = queued.shift() ?? null;
  publish(!!active);
}

export function requestDirectVolumeChoice(request: Request = consentOnly): Promise<boolean> {
  if (!listeners.size) return Promise.resolve(false);
  return new Promise(resolve => { queued.push({ resolve, request }); activateNext(); });
}

function cancelPendingWithoutPresenter() {
  const pending = active ? [active, ...queued] : [...queued];
  active = null;
  queued.length = 0;
  if (snapshot.open) publish(false);
  pending.forEach(item => item.resolve(false));
}

export function respondToDirectVolumeChoice(confirmed: boolean): void {
  if (!active) return;
  const { resolve } = active;
  active = null;
  publish(false);
  resolve(confirmed);
  queueMicrotask(activateNext);
}
