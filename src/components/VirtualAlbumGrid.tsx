import React, {
  useCallback,
  useImperativeHandle,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import {
  Virtuoso,
  VirtuosoGrid,
  type ListRange,
  type VirtuosoGridHandle,
  type VirtuosoHandle,
} from "react-virtuoso";
import {
  recordGridLayoutMeasurement,
  recordGridRender,
  recordGridResize,
  recordGridScroll,
  recordGridWindowStable,
  recordGridWindowUpdate,
  type GridDiagnosticMode,
} from "../utils/gridDiagnostics";
import "./discotheque.css";

const MINIMUM_CARD_WIDTH = 170;
const GRID_GAP = 24;
const CARD_TEXT_HEIGHT = 64;
const OVERSCAN_ROWS = 3;

export interface VirtualAlbumGridProps<T> {
  minimumCardWidth?: number;
  shelf?: boolean;
  cardExtraHeight?: number;
  items: readonly T[];
  getItemKey: (item: T) => React.Key;
  renderItem: (item: T) => React.ReactNode;
  scrollContainer: HTMLElement | null;
  resetKey?: string;
  diagnosticMode?: GridDiagnosticMode;
  onReachEnd?: () => void;
}

export interface VirtualAlbumGridHandle {
  scrollToIndex: (index: number) => void;
}

interface GridLayout {
  columns: number;
  cardWidth: number;
  cardHeight: number;
}

function layoutForWidth(width: number, minimumCardWidth: number, cardExtraHeight: number): GridLayout {
  const safeWidth = Math.max(0, Number.isFinite(width) ? width : 0);
  const safeMinimum = Number.isFinite(minimumCardWidth) && minimumCardWidth > 0
    ? minimumCardWidth : MINIMUM_CARD_WIDTH;
  const columns = Math.max(1, Math.floor((safeWidth + GRID_GAP) / (safeMinimum + GRID_GAP)));
  const cardWidth = Math.max(0, (safeWidth - GRID_GAP * (columns - 1)) / columns);
  return { columns, cardWidth, cardHeight: cardWidth + Math.max(0, cardExtraHeight) };
}

const sameLayout = (left: GridLayout, right: GridLayout) =>
  left.columns === right.columns && left.cardWidth === right.cardWidth && left.cardHeight === right.cardHeight;

function VirtualAlbumGridComponent<T>(
  {
    items,
    minimumCardWidth = MINIMUM_CARD_WIDTH,
    shelf = false,
    cardExtraHeight = CARD_TEXT_HEIGHT,
    getItemKey,
    renderItem,
    scrollContainer,
    resetKey,
    diagnosticMode,
    onReachEnd,
  }: VirtualAlbumGridProps<T>,
  ref: React.ForwardedRef<VirtualAlbumGridHandle>,
) {
  if (diagnosticMode !== undefined) recordGridRender();

  const rootRef = useRef<HTMLDivElement>(null);
  const gridVirtualizerRef = useRef<VirtuosoGridHandle>(null);
  const rowVirtualizerRef = useRef<VirtuosoHandle>(null);
  const pendingIndexRef = useRef<number | null>(null);
  const previousResetKey = useRef(resetKey);
  const previousRangeRef = useRef<ListRange | null>(null);
  const [layout, setLayout] = useState<GridLayout>(() => layoutForWidth(minimumCardWidth, minimumCardWidth, cardExtraHeight));

  const measureLayout = useCallback(() => {
    const width = rootRef.current?.clientWidth ?? 0;
    if (width <= 0) return;
    const next = layoutForWidth(width, minimumCardWidth, cardExtraHeight);
    setLayout((current) => {
      if (sameLayout(current, next)) return current;
      recordGridLayoutMeasurement();
      return next;
    });
  }, [cardExtraHeight, minimumCardWidth]);

  useLayoutEffect(() => {
    measureLayout();
    const root = rootRef.current;
    if (!root || typeof ResizeObserver === "undefined") return;
    let previousWidth = root.clientWidth;
    const observer = new ResizeObserver(() => {
      const nextWidth = root.clientWidth;
      if (nextWidth === previousWidth) return;
      previousWidth = nextWidth;
      if (diagnosticMode !== undefined) recordGridResize();
      measureLayout();
    });
    observer.observe(root);
    return () => observer.disconnect();
  }, [diagnosticMode, measureLayout]);

  useLayoutEffect(() => {
    if (diagnosticMode === undefined || !scrollContainer) return;
    const onScroll = () => recordGridScroll();
    scrollContainer.addEventListener("scroll", onScroll, { passive: true });
    return () => scrollContainer.removeEventListener("scroll", onScroll);
  }, [diagnosticMode, scrollContainer]);

  const scrollToIndex = useCallback((requestedIndex: number) => {
    if (items.length === 0 || !Number.isFinite(requestedIndex)) return;
    const index = Math.max(0, Math.min(items.length - 1, Math.trunc(requestedIndex)));
    if (shelf) {
      if (!rowVirtualizerRef.current) {
        pendingIndexRef.current = index;
        return;
      }
      rowVirtualizerRef.current.scrollToIndex(Math.floor(index / layout.columns));
      return;
    }
    if (!gridVirtualizerRef.current) {
      pendingIndexRef.current = index;
      return;
    }
    gridVirtualizerRef.current.scrollToIndex({ index, align: "start" });
  }, [items.length, layout.columns, shelf]);

  useImperativeHandle(ref, () => ({ scrollToIndex }), [scrollToIndex]);

  useLayoutEffect(() => {
    if (previousResetKey.current === resetKey) return;
    previousResetKey.current = resetKey;
    const root = rootRef.current;
    if (!scrollContainer || !root) {
      pendingIndexRef.current = 0;
      return;
    }
    const rootTop = root.getBoundingClientRect().top;
    const scrollTop = scrollContainer.getBoundingClientRect().top;
    scrollContainer.scrollTop = Math.max(0, scrollContainer.scrollTop + rootTop - scrollTop);
    scrollToIndex(0);
  }, [resetKey, scrollContainer, scrollToIndex]);

  useLayoutEffect(() => {
    const pendingIndex = pendingIndexRef.current;
    if (pendingIndex === null || !scrollContainer) return;
    if (shelf ? !rowVirtualizerRef.current : !gridVirtualizerRef.current) return;
    pendingIndexRef.current = null;
    scrollToIndex(pendingIndex);
  }, [items.length, layout.columns, scrollContainer, scrollToIndex, shelf]);

  const rangeChanged = useCallback((range: ListRange) => {
    const previous = previousRangeRef.current;
    if (previous?.startIndex === range.startIndex && previous.endIndex === range.endIndex) {
      recordGridWindowStable();
      return;
    }
    previousRangeRef.current = range;
    recordGridWindowUpdate();
  }, []);

  const rootStyle = {
    "--sonante-virtual-grid-columns": String(layout.columns),
    "--sonante-virtual-grid-item-height": `${layout.cardHeight}px`,
  } as React.CSSProperties;

  if (!scrollContainer) return <div ref={rootRef} className="relative w-full" style={rootStyle} />;

  if (shelf) {
    return (
      <div ref={rootRef} className="relative w-full" style={rootStyle}>
        <Virtuoso
          ref={rowVirtualizerRef}
          customScrollParent={scrollContainer}
          totalCount={Math.ceil(items.length / layout.columns)}
          computeItemKey={(rowIndex) => {
            const item = items[rowIndex * layout.columns];
            return item === undefined ? rowIndex : getItemKey(item);
          }}
          itemContent={(rowIndex) => {
            const start = rowIndex * layout.columns;
            return (
              <div
                className="album-shelf-row grid w-full gap-6"
                style={{
                  height: layout.cardHeight,
                  gridTemplateColumns: `repeat(${layout.columns}, minmax(0, 1fr))`,
                }}
              >
                {items.slice(start, start + layout.columns).map((item, column) => (
                  <div
                    key={getItemKey(item)}
                    data-grid-item-index={start + column}
                    className="album-shelf-item"
                  >
                    {renderItem(item)}
                  </div>
                ))}
              </div>
            );
          }}
          increaseViewportBy={{ top: layout.cardHeight * OVERSCAN_ROWS, bottom: layout.cardHeight * OVERSCAN_ROWS }}
          rangeChanged={rangeChanged}
          endReached={onReachEnd}
        />
      </div>
    );
  }

  return (
    <div ref={rootRef} className="relative w-full" style={rootStyle}>
      <VirtuosoGrid
        ref={gridVirtualizerRef}
        data={items}
        customScrollParent={scrollContainer}
        computeItemKey={(_index, item) => getItemKey(item)}
        itemContent={(_index, item) => (
          <div data-grid-item-index={_index} className="h-full min-w-0">
            {renderItem(item)}
          </div>
        )}
        listClassName="sonante-virtual-album-grid-list"
        itemClassName="sonante-virtual-album-grid-item"
        increaseViewportBy={{ top: layout.cardHeight * OVERSCAN_ROWS, bottom: layout.cardHeight * OVERSCAN_ROWS }}
        rangeChanged={rangeChanged}
        endReached={onReachEnd}
      />
    </div>
  );
}

export const VirtualAlbumGrid = React.forwardRef(VirtualAlbumGridComponent) as <T>(
  props: VirtualAlbumGridProps<T> & React.RefAttributes<VirtualAlbumGridHandle>,
) => React.ReactElement;
