export interface CheckableSource { id: string; label: string }

/** The folder a single-folder library means, or every folder when "All" is selected. */
export function librarySourcesToCheck(selected: string | null, options: readonly CheckableSource[]): CheckableSource[] {
  if (selected === null) return [...options];
  return options.filter(source => source.id === selected);
}

/** Folders are checked one at a time; a failure does not stop the others. */
export async function checkLibrarySources(sources: readonly CheckableSource[], verify: (sourceId: string) => Promise<boolean>) {
  let changed = false;
  const failed: { label: string; error: unknown }[] = [];
  for (const source of sources) {
    try { changed = await verify(source.id) || changed; }
    catch (error) { failed.push({ label: source.label, error }); }
  }
  return { changed, failed };
}
