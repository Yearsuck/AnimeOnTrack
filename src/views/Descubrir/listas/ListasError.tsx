import { useT } from "../../../i18n";

export interface ListasErrorProps {
  onRetry: () => void;
}

export function ListasError({ onRetry }: ListasErrorProps) {
  const t = useT();

  return (
    <div className="listas-error-box" role="alert">
      <div>
        <strong>{t("discover.listas.loadErrorTitle")}</strong>
      </div>
      <button type="button" className="btn btn-sm btn-ghost" onClick={onRetry}>
        {t("discover.listas.retry")}
      </button>
    </div>
  );
}
