import { useRef, useState } from "react";
import { exportLibrary, importLibraryFile, type LibraryExportFormat } from "../../api";
import { useT } from "../../i18n";

const FORMATS: { id: LibraryExportFormat; label: string }[] = [
  { id: "json", label: "settings.exportJson" },
  { id: "csv", label: "settings.exportCsv" },
];

/// "Exportar mi biblioteca": writes the cross-site library to a file in
/// Downloads, or the app's exports folder when that is not writable (JSON or CSV). Read-only on the database.
export function LibraryExportCard() {
  const t = useT();
  const [running, setRunning] = useState<LibraryExportFormat | null>(null);
  const [result, setResult] = useState<string | null>(null);

  const fileInput = useRef<HTMLInputElement>(null);
  const [importing, setImporting] = useState(false);

  async function importFile(file: File) {
    setImporting(true);
    setResult(null);
    try {
      const r = await importLibraryFile(await file.text());
      const done = t("settings.fileImportDone", { anime: r.anime, manga: r.manga, skipped: r.skipped });
      const missing = r.skipped_titles.length
        ? ` ${t("settings.fileImportMissing", { titles: r.skipped_titles.join(", ") })}`
        : "";
      setResult(done + missing);
    } catch (e) {
      setResult(t("errors.generic", { detail: String(e) }));
    } finally {
      setImporting(false);
    }
  }

  async function run(format: LibraryExportFormat) {
    setRunning(format);
    setResult(null);
    try {
      const r = await exportLibrary(format);
      setResult(t("settings.exportDone", { anime: r.counts.anime, manga: r.counts.manga, path: r.path }));
    } catch (e) {
      setResult(t("errors.generic", { detail: String(e) }));
    } finally {
      setRunning(null);
    }
  }

  return (
    <div className="settings-section">
      <h3 className="settings-section-title">{t("settings.exportHeading")}</h3>
      <p className="settings-section-desc">{t("settings.exportDesc")}</p>
      <div className="settings-export-actions">
        {FORMATS.map((f) => (
          <button key={f.id} className="btn settings-export-btn" onClick={() => run(f.id)} disabled={running !== null || importing}>
            {running === f.id ? t("settings.exporting") : t(f.label as never)}
          </button>
        ))}
        <button
          className="btn settings-export-btn"
          onClick={() => fileInput.current?.click()}
          disabled={running !== null || importing}
        >
          {importing ? t("settings.fileImporting") : t("settings.fileImport")}
        </button>
        <input
          ref={fileInput}
          type="file"
          accept=".json,application/json"
          hidden
          onChange={(e) => {
            const file = e.target.files?.[0];
            e.target.value = "";
            if (file) void importFile(file);
          }}
        />
      </div>
      {result && (
        <p className="muted settings-msg" role="status">
          {result}
        </p>
      )}
    </div>
  );
}
