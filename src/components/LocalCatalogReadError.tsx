import { useTranslation } from "react-i18next";
import { canRetryLocalCatalog, localCatalogErrorKey, type LocalAlbumCatalogState } from "../utils/localAlbumCatalog";
import { SourceState } from "./source/SourceBrowser";

export function LocalCatalogReadError({ catalog, updating, available, onRetry }: {
  catalog: LocalAlbumCatalogState;
  updating: boolean;
  available: boolean;
  onRetry: () => void;
}) {
  const { t } = useTranslation();
  if (!catalog.error) return null;
  // An error without its own text gets the general one: the raw message is technical and stays in the log.
  const key = localCatalogErrorKey(catalog.error);
  return <div className="px-8"><SourceState kind="error" compact message={key ? t(key) : t("localBrowser.catalogReadUnavailable")}
    action={catalog.error === "SOURCE_AVAILABILITY_UNSUPPORTED_FORMAT" ? undefined
      : { label: t("sourceBrowser.retry"), onClick: onRetry, disabled: !canRetryLocalCatalog(catalog, updating, available) }} /></div>;
}
