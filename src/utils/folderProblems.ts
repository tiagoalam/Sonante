export type FolderCause = "not_mounted" | "missing" | "unreadable" | "changed";
export type FolderRefusal = "empty" | "no_known_files";
export type FolderProblem = { folder: string; cause: FolderCause; refusal: FolderRefusal | null; canUseCurrent: boolean };
export type FolderAction = "use" | "remove";

export const folderActionCommand = (action: FolderAction) => action === "use" ? "local_folder_use_current" : "local_folder_remove";

/** "busy" is worth saying: the same button works a moment later. */
export function folderFailureReason(error: unknown): "busy" | "other" {
  return /FOLDER_ACTION_REFUSED:busy|in progress|em andamento|CONFIG_SAVE_BUSY/i.test(String(error)) ? "busy" : "other";
}
