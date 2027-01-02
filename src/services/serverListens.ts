import { invoke } from "@tauri-apps/api/core";
export type ServerSource = "plex" | "navidrome" | "jellyfin";

export interface ServerListensService { enabled: boolean; pending: number; error: string | null }
export type ServerListensStatus = { available: boolean } & Record<ServerSource, ServerListensService>;

export const serverListensService = {
  status: () => invoke<ServerListensStatus>("get_server_listens"),
  setEnabled: (source: ServerSource, enabled: boolean) => invoke<ServerListensStatus>("set_server_listens", { source, enabled }),
};
