/** One level of the catalog seen by folders. The folders are the ones the catalog recorded; nothing is read from disk. */
export interface FolderPlace { source: string | null; segments: readonly string[] }
export interface FolderEntry { name: string; place: FolderPlace; albumCount: number }
type Placed = { source_id?: string | null; folder_segments?: readonly string[]; title: string };

const byName = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" });
export const rootFolder: FolderPlace = { source: null, segments: [] };

/** A folder holding one record and nothing else is shown as that record. */
export function localFolderLevel<T extends Placed>(albums: readonly T[], place: FolderPlace,
  sourceName: (id: string) => string): { folders: FolderEntry[]; albums: T[] } {
  let source = place.source;
  if (source === null) {
    const sources = new Map<string, number>();
    for (const album of albums) if (album.source_id) sources.set(album.source_id, (sources.get(album.source_id) ?? 0) + 1);
    if (sources.size > 1) return { albums: [], folders: [...sources]
      .map(([id, albumCount]) => ({ name: sourceName(id), place: { source: id, segments: [] }, albumCount }))
      .sort((a, b) => byName.compare(a.name, b.name)) };
    source = sources.keys().next().value ?? null;
  }
  const depth = place.segments.length;
  const here: { album: T; name: string }[] = [];
  const below = new Map<string, { count: number; album: T; deeper: boolean }>();
  for (const album of albums) {
    if (album.source_id !== source) continue;
    const parts = album.folder_segments ?? [];
    if (parts.length < depth || place.segments.some((part, index) => parts[index] !== part)) continue;
    if (parts.length === depth) { here.push({ album, name: album.title }); continue; }
    const child = below.get(parts[depth]);
    if (child) { child.count++; child.deeper ||= parts.length > depth + 1; }
    else below.set(parts[depth], { count: 1, album, deeper: parts.length > depth + 1 });
  }
  const folders: FolderEntry[] = [];
  for (const [name, child] of below) {
    if (child.count === 1 && !child.deeper) here.push({ album: child.album, name });
    else folders.push({ name, place: { source, segments: [...place.segments, name] }, albumCount: child.count });
  }
  return { folders: folders.sort((a, b) => byName.compare(a.name, b.name)),
    albums: here.sort((a, b) => byName.compare(a.name, b.name)).map(item => item.album) };
}

export function parentFolder(place: FolderPlace): FolderPlace {
  return place.segments.length ? { source: place.source, segments: place.segments.slice(0, -1) } : rootFolder;
}
