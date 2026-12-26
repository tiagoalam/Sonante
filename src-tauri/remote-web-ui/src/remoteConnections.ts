/**
 * The browser opens at most six connections to the PC. One that was still opening when the network
 * went away stays open after its request is given up, until the system gives up too, about two
 * minutes later; loading the page again does not undo it. When six of them are stuck, nothing
 * reaches the PC any more. So, while nothing answers, only the state is asked, and few times.
 * Requests with and without credentials are counted apart by the browser, six each: the PC uses
 * neither cookies nor passwords, so the page may use the one with more room.
 */
export type ConnectionKind = "omit" | "same-origin";
export type RequestRole = "state" | "command" | "read";
const other = (kind: ConnectionKind): ConnectionKind => kind === "omit" ? "same-origin" : "omit";

/** A state that takes longer than this puts the connection in doubt. */
const SLOW_MS = 3_000;
/** How long a connection that never opened may keep its place. */
const HELD_MS = 135_000;
/** The browser may open a second connection for the first request, and one place is for the return. */
const LIMIT = 4;
const QUICK_TRIES = 3;
const PACE_MS = 15_000;
const LONG_PACE_MS = 23_000;

export class ConnectionBudget {
  private readonly now: () => number;
  private readonly held: Record<ConnectionKind, number[]> = { "omit": [], "same-origin": [] };
  private readonly states = new Set<{ since: number }>();
  /** The kind to use next: the one that answered last, or not the one that was given up last. */
  private preferred: ConnectionKind = "omit";
  private silent = false;
  private returned = false;
  private lastTry = Number.NEGATIVE_INFINITY;

  constructor(now: () => number = () => Date.now()) { this.now = now; }

  /** The page was told that the network left. */
  networkLost(): void { this.silent = true; }
  /** The page was told that it is back: one more try, now. */
  networkBack(): void { this.returned = true; }

  get doubtful(): boolean {
    return this.silent || [...this.states].some(({ since }) => this.now() - since >= SLOW_MS);
  }

  /** The connection kind for a request that may leave now, or null if it has to wait. */
  admit(role: RequestRole): ConnectionKind | null {
    const since = this.now() - HELD_MS;
    for (const kind of ["omit", "same-origin"] as const) this.held[kind] = this.held[kind].filter((at) => at > since);
    const kind = this.held[this.preferred].length > LIMIT ? other(this.preferred) : this.preferred;
    if (!this.doubtful) return kind;
    const stuck = this.held[kind].length;
    if (role === "command") return stuck <= LIMIT ? kind : null;
    if (role === "read" || this.states.size) return null;
    if (this.returned && stuck <= LIMIT) return kind;
    const free = stuck < LIMIT ? kind : this.held[other(kind)].length < LIMIT ? other(kind) : null;
    const total = this.held.omit.length + this.held["same-origin"].length;
    const pace = total < QUICK_TRIES ? 0 : total === QUICK_TRIES ? PACE_MS : LONG_PACE_MS;
    return this.now() - this.lastTry >= pace ? free : null;
  }

  /** Whether the kind that loads the page may be tried without taking the place of a state. */
  get mayProbe(): boolean { return this.held["same-origin"].length < 2; }

  /**
   * The request is leaving. Call `ended` once: with whether anything answered, null if it was given
   * up, or "unsent" if it was given up before it left.
   */
  begin(role: RequestRole, kind: ConnectionKind): (answered: boolean | null | "unsent") => void {
    const flight = { since: this.now() };
    const before = { lastTry: this.lastTry, returned: this.returned };
    if (role === "state") { this.states.add(flight); this.lastTry = flight.since; this.returned = false; }
    let over = false;
    return (answered) => {
      if (over) return;
      over = true;
      this.states.delete(flight);
      if (answered === "unsent") {
        // It took no place, so the next one has its turn.
        if (role === "state") { this.lastTry = before.lastTry; this.returned ||= before.returned; }
        return;
      }
      const old = this.now() - flight.since >= SLOW_MS;
      if (answered === null && (old || this.doubtful)) this.held[kind].push(flight.since);
      if (answered === null && old && role === "state") { this.silent = true; this.preferred = other(kind); }
      if (answered) {
        this.silent = false;
        this.returned = false;
        this.preferred = kind;
        // It has room, whatever was counted.
        this.held[kind] = this.held[kind].slice(-(LIMIT - 1));
      }
    };
  }
}
