import { useEffect, useRef, useState } from 'react';
import { Disc3 } from 'lucide-react';
import { remoteAlbumCover } from '../utils/navidromeArtwork';
import { useRemoteSource } from './source/RemoteSource';
import { useConnectionRetry } from '../utils/useConnectionRetry';

export function Artwork({ connection, id, className, onLoaded, onLoadError, mosaic = false }: {
    connection: string; id: string | null; className?: string; onLoaded?: () => void; onLoadError?: () => void; mosaic?: boolean;
}) {
    const cover = remoteAlbumCover[useRemoteSource().kind];
    const ref = useRef<HTMLDivElement>(null);
    const [near, setNear] = useState(false);
    const [src, setSrc] = useState<string | null>(null);
    const loaded = useRef(onLoaded), failed = useRef(onLoadError);
    loaded.current = onLoaded; failed.current = onLoadError;
    const retry = useConnectionRetry(ref, JSON.stringify([connection, id]), '200px');
    useEffect(() => {
        const element = ref.current;
        if (!element) return;
        if (typeof IntersectionObserver === 'undefined') { setNear(true); return; }
        const observer = new IntersectionObserver(entries => {
            if (entries.some(entry => entry.isIntersecting)) { setNear(true); observer.disconnect(); }
        }, { rootMargin: '200px' });
        observer.observe(element);
        return () => observer.disconnect();
    }, []);
    useEffect(() => {
        let live = true;
        setSrc(null);
        if (!near) return () => { live = false; };
        if (!id) { failed.current?.(); return () => { live = false; }; }
        void cover(connection, id, () => live).then(value => {
            if (!live) return;
            retry.settled();
            if (value) setSrc(value); else failed.current?.();
        }).catch(error => { if (live) { retry.failed(error); failed.current?.(); } });
        return () => { live = false; };
    }, [near, connection, id, retry.attempt]);
    return <div ref={ref} className={className ?? "flex aspect-square w-full items-center justify-center overflow-hidden rounded-lg bg-[var(--theme-surface-raised,#202020)] shadow-md"}>
        {src ? <img alt="" src={src} data-mosaic-art={mosaic ? "true" : undefined} onLoad={() => loaded.current?.()} onError={() => { setSrc(null); failed.current?.(); }} className="h-full w-full object-cover transition-transform duration-300 group-hover:scale-105" /> : <Disc3 size={40} className="text-[color:var(--theme-fg-faint,#444)]" />}
    </div>;
}
