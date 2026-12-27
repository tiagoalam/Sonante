/** A source that had music and now shows none looks like an unmounted disk, so the
 *  program stops before marking anything and the person decides. */
export async function askingIfEmptied<T>(run: (confirmEmpty?: boolean) => Promise<T>, ask: (count: number) => boolean): Promise<T> {
  try {
    return await run();
  } catch (error) {
    const found = /^SQLITE_SOURCE_NOW_EMPTY: (\d+)$/.exec(error instanceof Error ? error.message : String(error));
    if (!found) throw error;
    if (!ask(Number(found[1]))) throw new Error("SQLITE_SOURCE_NOW_EMPTY_DECLINED");
    return run(true);
  }
}
