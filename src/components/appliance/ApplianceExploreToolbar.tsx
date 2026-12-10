import type { ReactNode } from "react";
import { Compass, Headphones } from "lucide-react";
import { useTranslation } from "react-i18next";

export interface ApplianceExploreNavigation {
  sourceNavigation?: ReactNode;
  onPrepareSession?: () => void;
}

interface Props extends ApplianceExploreNavigation {
  librarySelector?: ReactNode;
  renewAction?: ReactNode;
}

export function ApplianceExploreToolbar({ sourceNavigation, onPrepareSession, librarySelector, renewAction }: Props) {
  const { t } = useTranslation();
  return <header className="appliance-explore-toolbar">
    <h1><Compass aria-hidden="true" />{t("explore.title")}</h1>
    {sourceNavigation && <div className="appliance-explore-source-navigation">{sourceNavigation}</div>}
    {librarySelector && <div className="appliance-explore-library-selector">{librarySelector}</div>}
    <div className="appliance-explore-actions">
      {renewAction}
      {onPrepareSession && <button type="button" className="appliance-explore-icon-button"
        aria-label={t("sessions.prepare")} title={t("sessions.prepare")} onClick={onPrepareSession}>
        <Headphones aria-hidden="true" />
      </button>}
    </div>
  </header>;
}
