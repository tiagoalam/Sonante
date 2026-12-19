import type { AudioDevice } from "../types/audio";

// A single presenter-bound question: which present device should Direct use?
// Without a mounted presenter the request resolves as cancelled, never as a guess.
type Listener = () => void;
export interface DirectDevicePromptState { open: boolean; devices: AudioDevice[]; current: string }

const closed: DirectDevicePromptState = { open: false, devices: [], current: "" };
let snapshot = closed;
let active: ((id: string | null) => void) | null = null;
const listeners = new Set<Listener>();

export function getDirectDevicePromptSnapshot(): DirectDevicePromptState { return snapshot; }

function publish(next: DirectDevicePromptState) { snapshot = next; listeners.forEach(listener => listener()); }

export function subscribeDirectDevicePrompt(listener: Listener): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
    if (!listeners.size) respondToDirectDevicePrompt(null);
  };
}

export function requestDirectDevice(devices: AudioDevice[], current: string): Promise<string | null> {
  if (!listeners.size || active) return Promise.resolve(null);
  return new Promise(resolve => {
    active = resolve;
    publish({ open: true, devices, current });
  });
}

export function respondToDirectDevicePrompt(id: string | null): void {
  const resolve = active;
  if (!resolve) return;
  active = null;
  publish(closed);
  resolve(id);
}
