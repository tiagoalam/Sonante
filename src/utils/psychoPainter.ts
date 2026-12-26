import { PsychoSession, type PsychoPicture, type PsychoRequest } from "./psychoEngine";

const FIRST_ANSWER_MS = 4000;
export interface PsychoPainter {
  /** One picture at a time: while true, a new request is refused, never queued. */
  readonly busy: boolean;
  /** False when this browser could not start the worker; the caller must ask for little. */
  readonly separate: boolean;
  ask(request: PsychoRequest): boolean;
  dispose(): void;
}

export function createPsychoPainter(done: (picture: PsychoPicture) => void,
  start: () => Worker = () => new Worker(new URL("../workers/psycho.worker.ts", import.meta.url), { type: "module" })): PsychoPainter {
  let worker: Worker | null = null, session: PsychoSession | null = null;
  let waiting: PsychoRequest | null = null, disposed = false, answered = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const finish = (picture: PsychoPicture) => { waiting = null; if (!disposed) done(picture); };
  const compute = (request: PsychoRequest) => {
    timer = setTimeout(() => { if (!disposed) finish((session ??= new PsychoSession()).compute(request)); }, 0);
  };
  const giveUp = () => {
    clearTimeout(timer);
    worker?.terminate(); worker = null;
    // The pixels may have gone with the worker; the session creates its own.
    if (waiting && !disposed) compute(waiting = { ...waiting, pixels: undefined });
  };
  try {
    worker = start();
    worker.onmessage = (event: MessageEvent<PsychoPicture>) => { answered = true; clearTimeout(timer); finish(event.data); };
    worker.onerror = event => { event.preventDefault?.(); giveUp(); };
    worker.onmessageerror = giveUp;
  } catch { worker = null; }
  return {
    get busy() { return waiting !== null; },
    get separate() { return worker !== null; },
    ask(request) {
      if (disposed || waiting) return false;
      waiting = request;
      if (!worker) { compute(request); return true; }
      if (!answered) timer = setTimeout(giveUp, FIRST_ANSWER_MS);
      worker.postMessage(request, request.pixels ? [request.pixels] : []);
      return true;
    },
    dispose() { disposed = true; clearTimeout(timer); worker?.terminate(); worker = null; waiting = null; },
  };
}
