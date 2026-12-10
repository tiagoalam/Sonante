import type { ReactNode } from "react";
import { SlidersHorizontal } from "lucide-react";
import { useTranslation } from "react-i18next";

interface Props {
  title: string;
  count?: ReactNode;
  sourceNavigation?: ReactNode;
  librarySelection?: ReactNode;
  categories?: ReactNode;
  sort?: ReactNode;
  filters?: ReactNode;
  status?: ReactNode;
}

export function ApplianceLibraryToolbar({ title, count, sourceNavigation, librarySelection, categories, sort, filters, status }: Props) {
  const { t } = useTranslation();
  return <header className="appliance-library-toolbar">
    <div className="appliance-library-heading">
      <div className="appliance-library-title-group">
        <h1>{title}</h1>
        {count && <span className="appliance-library-count">{count}</span>}
      </div>
      <div className="appliance-library-context">
        {sourceNavigation}
        {librarySelection}
        {status}
      </div>
    </div>
    <div className="appliance-library-controls">
      {categories && <nav className="appliance-library-categories" aria-label={title}>{categories}</nav>}
      {sort}
      {filters && <details className="appliance-library-filter-disclosure">
        <summary><SlidersHorizontal size={18} aria-hidden="true" /><span>{t("appliance.filters")}</span></summary>
        <div className="appliance-library-filter-panel">{filters}</div>
      </details>}
    </div>
  </header>;
}
