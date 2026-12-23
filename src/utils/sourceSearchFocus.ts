/** Marks the search field of a source screen (Local, Plex, Subsonic). */
export const SOURCE_SEARCH = { "data-source-search": true } as const;

/** Ctrl+F: focus the search field on screen. In Appliance it may sit inside the closed "Options" panel, which is opened. */
export function focusSourceSearch(root: ParentNode = document): boolean {
  for (const input of root.querySelectorAll<HTMLInputElement>("input[data-source-search]")) {
    const panel = input.closest("details");
    const opened = panel?.open ?? true;
    if (panel) panel.open = true;
    if (input.getClientRects().length > 0) {
      input.focus();
      input.select();
      return true;
    }
    if (panel) panel.open = opened;
  }
  return false;
}
