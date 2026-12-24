import type { PersonalCollection, PersonalCollectionMember, PersonalCollectionResolution } from "../services/sqliteLibrary";
import { validThumbnail } from "./localAlbumThumbnails.ts";

export const PERSONAL_COLLECTION_MOSAIC_CACHE_KEY = "sonante.personalCollectionMosaics.v1";
export const MAX_COLLECTION_MOSAICS = 80;
export const MAX_COLLECTION_MOSAIC_BYTES = 24 * 1024;
export const MAX_COLLECTION_MOSAICS_STORAGE_BYTES = 768 * 1024;
export const COLLECTION_MOSAIC_REVALIDATE_MS = 24 * 60 * 60 * 1000;
const object = (value: unknown): value is Record<string, unknown> => value !== null && typeof value === "object" && !Array.isArray(value);
const byteLength = (value: string) => new TextEncoder().encode(value).byteLength;

export type CollectionMosaicResolutionState = { result: PersonalCollectionResolution | null; error: boolean };
export type CollectionMosaicCacheHit = { image: string; artworkKey: string; fresh: boolean };
type CacheEntry = { collectionKey: string; baseKey: string; artworkKey: string; image: string; storedAt: number };
type CacheStorage = Pick<Storage, "getItem" | "setItem">;

async function digest(value: unknown): Promise<string> {
  const bytes = new TextEncoder().encode(JSON.stringify(value));
  const result = await crypto.subtle.digest("SHA-256", bytes);
  return [...new Uint8Array(result)].map(byte => byte.toString(16).padStart(2, "0")).join("");
}

export async function collectionMosaicCacheIdentity(
  profileNamespace: string,
  collection: PersonalCollection,
  members: readonly PersonalCollectionMember[],
  sourceContextRevision: string | number,
): Promise<{ collectionKey: string; baseKey: string }> {
  const collectionKey = await digest(["sonante-collection", profileNamespace, collection.id]);
  const orderedMembers = members.map(member => [member.id, member.position, member.source, member.scope, member.reference]);
  const baseKey = await digest(["sonante-mosaic-v1", collectionKey, collection.updated_ns, orderedMembers, sourceContextRevision]);
  return { collectionKey, baseKey };
}

export function collectionMosaicArtworkKey(
  members: readonly PersonalCollectionMember[],
  resolutions: Readonly<Record<number, CollectionMosaicResolutionState>>,
): Promise<string> {
  const signature = members.map(member => {
    const state = resolutions[member.id];
    const artwork = state?.result?.artwork;
    const artworkIdentity = artwork?.source === "plex"
      ? ["plex", artwork.image.server_id, artwork.image.path]
      : artwork?.source === "subsonic" || artwork?.source === "jellyfin"
        ? [artwork.source, artwork.connection_id, artwork.cover_id]
        : null;
    return [member.id, state?.error ? "check-failed" : state?.result?.status ?? "pending",
      state?.result?.target ?? null, artworkIdentity, state?.result?.artwork_revision ?? null];
  });
  return digest(["sonante-mosaic-artwork-v1", signature]);
}

export function collectionMosaicContentKey(artworkKey: string, image: string): Promise<string> {
  return digest(["sonante-mosaic-content-v1", artworkKey, image]);
}

export class PersonalCollectionMosaicCache {
  private readonly storage: () => CacheStorage;
  private readonly now: () => number;
  constructor(storage: () => CacheStorage, now = () => Date.now()) {
    this.storage = storage;
    this.now = now;
  }

  private read(): CacheEntry[] {
    let raw: string | null;
    try { raw = this.storage().getItem(PERSONAL_COLLECTION_MOSAIC_CACHE_KEY); } catch { return []; }
    if (!raw || byteLength(raw) > MAX_COLLECTION_MOSAICS_STORAGE_BYTES) return [];
    let record: unknown;
    try { record = JSON.parse(raw); } catch { return []; }
    if (!object(record) || record.version !== 1 || !Array.isArray(record.entries)) return [];
    const valid: CacheEntry[] = [];
    for (const value of record.entries) {
      if (!object(value) || !/^[a-f0-9]{64}$/.test(String(value.collectionKey))
        || !/^[a-f0-9]{64}$/.test(String(value.baseKey)) || !/^[a-f0-9]{64}$/.test(String(value.artworkKey))
        || !Number.isSafeInteger(value.storedAt) || Number(value.storedAt) <= 0
        || typeof value.image !== "string" || value.image.length > MAX_COLLECTION_MOSAIC_BYTES || !validThumbnail(value.image)) continue;
      valid.push(value as CacheEntry);
      if (valid.length >= MAX_COLLECTION_MOSAICS) break;
    }
    return valid;
  }

  private write(entries: CacheEntry[]): boolean {
    while (entries.length > MAX_COLLECTION_MOSAICS || byteLength(JSON.stringify({ version: 1, entries })) > MAX_COLLECTION_MOSAICS_STORAGE_BYTES) entries.pop();
    try { this.storage().setItem(PERSONAL_COLLECTION_MOSAIC_CACHE_KEY, JSON.stringify({ version: 1, entries })); return true; }
    catch { return false; }
  }

  get(baseKey: string, collectionKey?: string): CollectionMosaicCacheHit | null {
    if (!/^[a-f0-9]{64}$/.test(baseKey)) return null;
    let entries = this.read();
    if (collectionKey && /^[a-f0-9]{64}$/.test(collectionKey)) {
      const current = entries.filter(item => item.collectionKey !== collectionKey || item.baseKey === baseKey);
      if (current.length !== entries.length) { this.write(current); entries = current; }
    }
    const entry = entries.find(item => item.baseKey === baseKey);
    if (!entry) return null;
    return { image: entry.image, artworkKey: entry.artworkKey,
      fresh: this.now() - entry.storedAt < COLLECTION_MOSAIC_REVALIDATE_MS };
  }

  put(collectionKey: string, baseKey: string, artworkKey: string, image: string): boolean {
    if (![collectionKey, baseKey, artworkKey].every(value => /^[a-f0-9]{64}$/.test(value))
      || image.length > MAX_COLLECTION_MOSAIC_BYTES || !validThumbnail(image)) return false;
    const entries = this.read().filter(entry => entry.collectionKey !== collectionKey && entry.baseKey !== baseKey);
    entries.unshift({ collectionKey, baseKey, artworkKey, image, storedAt: this.now() });
    while (entries.length > MAX_COLLECTION_MOSAICS || byteLength(JSON.stringify({ version: 1, entries })) > MAX_COLLECTION_MOSAICS_STORAGE_BYTES) entries.pop();
    if (!entries.length || entries[0].baseKey !== baseKey) return false;
    return this.write(entries);
  }
}

export const personalCollectionMosaicCache = new PersonalCollectionMosaicCache(() => window.localStorage);

export function chooseCollectionMosaicMembers(
  members: readonly PersonalCollectionMember[],
  limit = 4,
): PersonalCollectionMember[] {
  const boundedLimit = Math.max(0, Math.min(4, Math.floor(limit)));
  return [...members]
    .sort((left, right) => left.position - right.position || left.id - right.id)
    .slice(0, boundedLimit);
}

export function collectionMosaicSlotClass(count: number, index: number): string {
  if (count <= 1) return "col-span-2 row-span-2";
  if (count === 2) return "row-span-2";
  if (count === 3 && index === 0) return "row-span-2";
  return "";
}

export function collectionMosaicSlotRect(count: number, index: number, width: number, height: number) {
  const gap = 1;
  if (count <= 1) return { x: 0, y: 0, width, height };
  const left = Math.floor((width - gap) / 2), right = width - gap - left;
  const top = Math.floor((height - gap) / 2), bottom = height - gap - top;
  if (count === 2) return { x: index === 0 ? 0 : left + gap, y: 0, width: index === 0 ? left : right, height };
  if (count === 3 && index === 0) return { x: 0, y: 0, width: left, height };
  if (count === 3) return { x: left + gap, y: index === 1 ? 0 : top + gap, width: right, height: index === 1 ? top : bottom };
  return { x: index % 2 === 0 ? 0 : left + gap, y: index < 2 ? 0 : top + gap,
    width: index % 2 === 0 ? left : right, height: index < 2 ? top : bottom };
}

function safeMosaicImage(image: HTMLImageElement): boolean {
  const source = image.currentSrc || image.src;
  return image.complete && image.naturalWidth > 0 && image.naturalHeight > 0
    && source.length <= 24 * 1024 * 1024
    && (/^data:image\/(?:jpeg|png|webp);base64,/.test(source) || source.startsWith("blob:"));
}

export function composeCollectionMosaicThumbnail(
  images: readonly HTMLImageElement[],
  makeCanvas: () => HTMLCanvasElement = () => document.createElement("canvas"),
): string | null {
  if (!images.length || images.length > 4 || !images.every(safeMosaicImage)) return null;
  try {
    const width = 160, height = 100;
    const canvas = makeCanvas(); canvas.width = width; canvas.height = height;
    const context = canvas.getContext("2d");
    if (!context) return null;
    context.fillStyle = "#242424"; context.fillRect(0, 0, width, height);
    images.forEach((image, index) => {
      const box = collectionMosaicSlotRect(images.length, index, width, height);
      const sourceAspect = image.naturalWidth / image.naturalHeight, targetAspect = box.width / box.height;
      let sx = 0, sy = 0, sw = image.naturalWidth, sh = image.naturalHeight;
      if (sourceAspect > targetAspect) { sw = image.naturalHeight * targetAspect; sx = (image.naturalWidth - sw) / 2; }
      else { sh = image.naturalWidth / targetAspect; sy = (image.naturalHeight - sh) / 2; }
      context.drawImage(image, sx, sy, sw, sh, box.x, box.y, box.width, box.height);
    });
    const jpeg = canvas.toDataURL("image/jpeg", 0.72);
    return jpeg.length <= MAX_COLLECTION_MOSAIC_BYTES && validThumbnail(jpeg) ? jpeg : null;
  } catch { return null; }
}
