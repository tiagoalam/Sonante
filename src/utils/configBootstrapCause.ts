/** Why the initial settings could not be loaded, from the backend's own fixed phrases. */
export type ConfigBootstrapCause = "invalid" | "unreadable";

export function configBootstrapCause(error: unknown): ConfigBootstrapCause | null {
  const text = typeof error === "string" ? error : error instanceof Error ? error.message : "";
  if (text.includes("config.json contém dados inválidos")) return "invalid";
  if (text.includes("Falha ao ler config.json")) return "unreadable";
  return null;
}
