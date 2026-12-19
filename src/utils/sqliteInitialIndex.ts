import type { SqliteIndexProgress, SqliteInitialIndexSnapshot } from "../services/sqliteLibrary";

export function observeInitialSqliteIndex(
  subscribe: (receive: (snapshot: SqliteInitialIndexSnapshot) => void) => Promise<() => void>,
  read: () => Promise<SqliteInitialIndexSnapshot>,
  receive: (snapshot: SqliteInitialIndexSnapshot) => void,
  reportError: (error: unknown) => void,
): () => void {
  let disposed = false;
  let sequence = -1;
  let unsubscribe: (() => void) | undefined;
  const accept = (snapshot: SqliteInitialIndexSnapshot) => {
    if (disposed || snapshot.sequence <= sequence) return;
    sequence = snapshot.sequence;
    receive(snapshot);
  };
  const report = (error: unknown) => {
    if (!disposed) reportError(error);
  };
  void subscribe(accept).catch(report).then(stop => {
    if (disposed) {
      stop?.();
      return;
    }
    unsubscribe = stop || undefined;
    return read().then(accept).catch(report);
  });
  return () => {
    disposed = true;
    unsubscribe?.();
  };
}

export function initialSqliteIndexActivity(
  snapshot: SqliteInitialIndexSnapshot | null,
  failureMessage: string,
  libraryName: string,
): SqliteIndexProgress | null {
  const roots = snapshot?.roots ?? [];
  const current = roots.find(root => root.status === "indexing")
    ?? roots.find(root => root.status === "pending")
    ?? roots.find(root => root.status === "failed")
    ?? roots.filter(root => root.progress).slice(-1)[0];
  const retryRequired = snapshot?.retryRequired === true;
  if (!current && !retryRequired) return null;
  const status = retryRequired ? "failed" : current?.status ?? "failed";
  const progress = current?.progress;
  const runningPhase = progress?.phase === "completed" ? "persisting" : progress?.phase ?? "scanning";
  const phase = status === "complete" ? "completed" : status === "indexing" ? runningPhase : status;
  return {
    operation: "add",
    entriesVisited: 0,
    filesExamined: 0,
    audioFilesFound: 0,
    metadataProcessed: 0,
    metadataTotal: 0,
    identifiedAlbums: 0,
    identifiedArtists: 0,
    countsProvisional: phase === "scanning",
    ...progress,
    operationId: current?.operationId ?? "initial-local",
    sourceName: current?.sourceName ?? libraryName,
    phase,
    ...(status === "failed" ? { errorMessage: failureMessage } : {}),
  };
}
