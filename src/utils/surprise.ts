/** "Surprise record": one drawn at random, never the one of the previous draw while there is another. */
export function pickAlbum<T>(items: readonly T[], idOf: (item: T) => string, last: string | null, random = Math.random): T | null {
  const others = items.filter(item => idOf(item) !== last);
  const from = others.length ? others : items;
  return from.length ? from[Math.min(from.length - 1, Math.floor(random() * from.length))] : null;
}

/** The same over a list the server only hands out in pages. `known` is its size when the pages do not say it. */
export async function pickPaged<T>(read: (offset: number) => Promise<{ items: T[]; total: number | null }>,
  idOf: (item: T) => string, last: string | null, known: number | null = null, random = Math.random): Promise<T | null> {
  const first = await read(0);
  const total = first.total ?? known ?? first.items.length;
  if (total <= first.items.length) return pickAlbum(first.items, idOf, last, random);
  const offset = Math.min(total - 1, Math.floor(random() * total));
  const page = offset ? (await read(offset)).items : first.items;
  if (page.length && idOf(page[0]) !== last) return page[0];
  // The same record again, or a size that was larger than the list.
  return pickAlbum(first.items, idOf, last, random);
}
