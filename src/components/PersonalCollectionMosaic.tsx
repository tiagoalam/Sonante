import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Layers3 } from "lucide-react";
import type { PersonalCollection, PersonalCollectionMember, PersonalCollectionResolution } from "../services/sqliteLibrary";
import type { CollectionMosaicCacheHit, CollectionMosaicResolutionState } from "../utils/personalCollectionMosaic";
import {
  collectionMosaicArtworkKey,
  collectionMosaicContentKey,
  collectionMosaicSlotClass,
  composeCollectionMosaicThumbnail,
  personalCollectionMosaicCache,
} from "../utils/personalCollectionMosaic";
import { PersonalCollectionArtwork } from "./PersonalCollectionArtwork";

type Props = {
  collection: PersonalCollection;
  members: readonly PersonalCollectionMember[];
  resolutions: Readonly<Record<number, CollectionMosaicResolutionState>>;
  cacheIdentity: { collectionKey: string; baseKey: string } | null;
  cached: CollectionMosaicCacheHit | null;
};

export function PersonalCollectionMosaic({ collection, members, resolutions, cacheIdentity, cached }: Props) {
  const root = useRef<HTMLSpanElement>(null);
  const [settled, setSettled] = useState<Record<number, boolean>>({});
  const [built, setBuilt] = useState<{ baseKey: string; image: string } | null>(null);
  const count = members.length;
  const artworkSignature = useMemo(() => members.map(member => {
    const state = resolutions[member.id];
    return [member.id, state?.error ? "check-failed" : state?.result?.status ?? "pending",
      state?.result?.target ?? null, state?.result?.artwork ?? null, state?.result?.artwork_revision ?? null];
  }), [members, resolutions]);
  const resolutionReady = count > 0 && members.every(member => {
    const state = resolutions[member.id];
    return Boolean(state && (state.error || state.result));
  });
  const artworkReady = resolutionReady && members.every(member => Object.prototype.hasOwnProperty.call(settled, member.id));
  const canCompose = artworkReady && members.every(member => {
    const state = resolutions[member.id];
    return state?.result?.status === "available" && Boolean(state.result.target) && settled[member.id] === true;
  });
  const reportSettled = useCallback((memberId: number, available: boolean) => {
    setSettled(value => value[memberId] === available ? value : { ...value, [memberId]: available });
  }, []);

  useEffect(() => { setSettled({}); setBuilt(null); }, [cacheIdentity?.baseKey, collection.updated_ns]);

  useEffect(() => {
    if (!canCompose || !cacheIdentity || !root.current) return;
    const node = root.current;
    const images = [...node.querySelectorAll<HTMLImageElement>("img[data-mosaic-art='true']")];
    if (images.length !== count) return;
    const image = composeCollectionMosaicThumbnail(images);
    if (!image) return;
    let live = true;
    void collectionMosaicArtworkKey(members, resolutions as Record<number, CollectionMosaicResolutionState>)
      .then(key => collectionMosaicContentKey(key, image))
      .then(artworkKey => {
        if (!live) return;
        personalCollectionMosaicCache.put(cacheIdentity.collectionKey, cacheIdentity.baseKey, artworkKey, image);
        setBuilt({ baseKey: cacheIdentity.baseKey, image });
      }).catch(() => {});
    return () => { live = false; };
  }, [canCompose, cacheIdentity, count, artworkSignature]);

  const image = (built && built.baseKey === cacheIdentity?.baseKey ? built.image : null) ?? cached?.image ?? null;
  const showArtwork = !image && artworkReady;
  return <span ref={root} className="relative block h-full w-full overflow-hidden rounded-lg bg-[var(--theme-surface-raised,#242424)]">
    {image && <img alt="" aria-hidden="true" src={image} className="absolute inset-0 z-10 h-full w-full object-cover" />}
    {count > 0 && <span className={`absolute inset-0 grid grid-cols-2 grid-rows-2 gap-px bg-[var(--theme-surface-hover,#2B2B2B)] ${image || !showArtwork ? "opacity-0" : "opacity-100"}`} aria-hidden="true">
      {members.map((member, index) => {
        const result: PersonalCollectionResolution | null = resolutions[member.id]?.result ?? null;
        const available = result?.status === "available";
        return <span key={JSON.stringify([collection.id, member.id, result?.target ?? null, result?.artwork ?? null])}
          className={`min-h-0 min-w-0 overflow-hidden bg-[var(--theme-surface-panel,#191919)] ${collectionMosaicSlotClass(count, index)}`}>
          <PersonalCollectionArtwork source={member.source} target={available ? result?.target ?? null : null} artwork={available ? result?.artwork ?? null : null}
            onArtworkSettled={value => reportSettled(member.id, value)} />
        </span>;
      })}
    </span>}
    {!image && !showArtwork && <span className="absolute inset-0 z-10 flex items-center justify-center text-[color:var(--theme-fg-accent,#E5A00D)]"><Layers3 size={32} /></span>}
  </span>;
}
