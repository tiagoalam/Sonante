import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { RecordCredits } from "./recordCredits";

/** Kept between visits, so that the sleeve of an album is there when it opens again. */
let last: RecordCredits | null = null;

/** Asks only while `wanted`: nothing is read before an album is opened. */
export function useRecordCredits(wanted: boolean, album: string | null): RecordCredits | null {
  const [value, setValue] = useState(last);
  useEffect(() => {
    if (!wanted) return;
    let live = true, timer: ReturnType<typeof setTimeout> | undefined;
    const read = (refresh: boolean) => void invoke<RecordCredits>('record_credits', { refresh, album: refresh ? album : null }).then(next => {
      if (!live) return;
      last = next; setValue(next);
      if (next.reading) timer = setTimeout(() => read(false), 10_000);
    }, () => {});
    read(true);
    return () => { live = false; clearTimeout(timer); };
  }, [wanted, album]);
  return value;
}
