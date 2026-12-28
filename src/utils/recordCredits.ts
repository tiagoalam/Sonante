import type { LocalAlbum } from "../types/local";

export type CreditField = 'labels' | 'conductors' | 'performers' | 'producers' | 'lyricists' | 'arrangers';
export interface RecordCredit {
  labels?: string[]; original_year?: number; conductors?: string[]; performers?: [string, string | null][];
  producers?: string[]; lyricists?: string[]; arrangers?: string[];
}
export interface RecordCredits { reading: boolean; done: number; total: number; albums: Record<string, RecordCredit> }

export const CREDIT_FIELDS: readonly CreditField[] = ['labels', 'conductors', 'performers', 'producers', 'lyricists', 'arrangers'];

/** The names of one field of one record, once each, as its files write them. */
export function creditNames(credit: RecordCredit, field: CreditField): { name: string; roles: string[] }[] {
  const values = new Map<string, string[]>();
  if (field === 'performers') {
    for (const [name, role] of credit.performers ?? []) {
      const roles = values.get(name) ?? [];
      if (role && !roles.includes(role)) roles.push(role);
      values.set(name, roles);
    }
  } else for (const name of credit[field] ?? []) values.set(name, []);
  return [...values].map(([name, roles]) => ({ name, roles }));
}

/** The records that write exactly this name in this field. Similar names are not joined. */
export function albumsWithCredit(albums: readonly LocalAlbum[], credits: Record<string, RecordCredit>, field: CreditField, name: string): LocalAlbum[] {
  return albums.filter(album => {
    const credit = credits[album.id];
    return !!credit && creditNames(credit, field).some(value => value.name === name);
  });
}
