import { Component, Fragment, type ErrorInfo, type ReactNode } from "react";
import { useT } from "../i18n";
import { formatErrorDetails, isChunkLoadError, markHandled } from "../lib/errorReport";
import { Icon } from "./Icon";

interface Props {
  /** Screen name, shown in the copied details. */
  name: string;
  /** Changing it clears a previous crash (e.g. another series was opened). */
  resetKey?: unknown;
  /** Shown as a Back/Close button in the fallback (detail screens, reader). */
  onBack?: () => void;
  backLabel?: string;
  /** Full-screen fallback for position:fixed screens (the reader). */
  fixed?: boolean;
  children: ReactNode;
}
interface State {
  error: Error | null;
  stack: string | null;
  attempt: number;
}

function Fallback({
  name,
  error,
  stack,
  onReload,
  onBack,
  backLabel,
  fixed,
}: {
  name: string;
  error: Error;
  stack: string | null;
  onReload: () => void;
  onBack?: () => void;
  backLabel?: string;
  fixed?: boolean;
}) {
  const t = useT();
  const card = (
    <div className="error-card" role="alert">
      <h2 className="error-card-title">{t("error.title")}</h2>
      <p className="error-card-body">{t("error.body")}</p>
      <div className="error-card-actions">
        {onBack && (
          <button className="btn" onClick={onBack}>
            <Icon name="back" /> {backLabel ?? t("common.back")}
          </button>
        )}
        <button className="btn btn-primary" onClick={onReload}>
          {t("error.reload")}
        </button>
        <button
          className="btn"
          onClick={() => void navigator.clipboard?.writeText(formatErrorDetails(name, error, stack)).catch(() => {})}
        >
          {t("error.copy")}
        </button>
      </div>
    </div>
  );
  return fixed ? <div className="error-card-fixed">{card}</div> : card;
}

/** Keeps a render crash inside one screen: the top bar and tabs stay alive. */
export class ErrorBoundary extends Component<Props, State> {
  state: State = { error: null, stack: null, attempt: 0 };

  static getDerivedStateFromError(error: Error): Partial<State> {
    // Before React can report it to window, so the global handler does not log it twice.
    markHandled(error);
    return { error };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error(`[error-boundary:${this.props.name}]`, error);
    this.setState({ stack: info.componentStack ?? null });
  }

  componentDidUpdate(prev: Props) {
    if (this.state.error && prev.resetKey !== this.props.resetKey) {
      this.setState({ error: null, stack: null });
    }
  }

  private reload = () => {
    // A failed lazy chunk stays rejected inside React.lazy: only a page reload retries it.
    if (this.state.error && isChunkLoadError(this.state.error)) {
      window.location.reload();
      return;
    }
    this.remount();
  };

  private remount = () => this.setState((s) => ({ error: null, stack: null, attempt: s.attempt + 1 }));

  render() {
    const { error, stack, attempt } = this.state;
    if (error) return <Fallback name={this.props.name} error={error} stack={stack} onReload={this.reload} onBack={this.props.onBack} backLabel={this.props.backLabel} fixed={this.props.fixed} />;
    // The key remounts the children from scratch on Reload.
    return <Fragment key={attempt}>{this.props.children}</Fragment>;
  }
}
