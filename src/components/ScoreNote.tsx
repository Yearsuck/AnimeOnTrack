import { useCallback, useEffect, useRef, useState } from "react";
import type { UserReview } from "../api";
import { useT } from "../i18n";
import {
  NOTE_COUNTER_FROM,
  NOTE_MAX,
  formatScore,
  noteLength,
  noteToSave,
  parseScoreInput,
} from "../lib/userScore";
import "../styles/score.css";

type Save = "idle" | "saving" | "saved" | "error";

const SCORE_DEBOUNCE_MS = 500;
const NOTE_DEBOUNCE_MS = 800;

/**
 * The user's own score (0-10, half steps) and note for one title. Loads the stored
 * values itself; the parent keys it by title id so a different title remounts it.
 */
export function ScoreNote({
  load,
  saveScore,
  saveNote,
  onSaved,
}: {
  load: () => Promise<UserReview>;
  saveScore: (score: number | null) => Promise<void>;
  saveNote: (note: string | null) => Promise<void>;
  /** Called after a successful write, so lists that show the score can reload. */
  onSaved?: () => void;
}) {
  const t = useT();
  const [scoreText, setScoreText] = useState("");
  const [note, setNote] = useState("");
  const [loaded, setLoaded] = useState(false);
  const [scoreState, setScoreState] = useState<Save>("idle");
  const [noteState, setNoteState] = useState<Save>("idle");
  // Latest text, so a flush on unmount sees what the user typed last.
  const scoreTextRef = useRef("");
  const noteRef = useRef("");
  // `want` is what the database should hold (set before the call); `saved` what it is known to hold.
  const wantScore = useRef<number | null>(null);
  const savedScore = useRef<number | null>(null);
  const wantNote = useRef<string | null>(null);
  const savedNote = useRef<string | null>(null);
  const scoreSeq = useRef(0);
  const noteSeq = useRef(0);
  const scoreTimer = useRef<number | null>(null);
  const noteTimer = useRef<number | null>(null);
  const alive = useRef(true);
  const fns = useRef({ saveScore, saveNote, onSaved });
  fns.current = { saveScore, saveNote, onSaved };

  const commitScore = useCallback((text: string, final: boolean) => {
    if (scoreTimer.current) window.clearTimeout(scoreTimer.current);
    scoreTimer.current = null;
    const parsed = parseScoreInput(text);
    if (parsed === "invalid") {
      // Partial text ("8.") is never "clear": wait for more, and only complain once the user is done.
      if (final && alive.current) setScoreState("error");
      return;
    }
    if (parsed === wantScore.current) {
      if (alive.current) setScoreState((s) => (s === "error" ? "idle" : s));
      return;
    }
    wantScore.current = parsed;
    const seq = ++scoreSeq.current;
    if (alive.current) setScoreState("saving");
    fns.current
      .saveScore(parsed)
      .then(() => {
        if (seq !== scoreSeq.current) return;
        savedScore.current = parsed;
        if (alive.current) setScoreState("saved");
        fns.current.onSaved?.();
      })
      .catch(() => {
        if (seq !== scoreSeq.current) return;
        wantScore.current = savedScore.current;
        if (alive.current) setScoreState("error");
      });
  }, []);

  const commitNote = useCallback((text: string) => {
    if (noteTimer.current) window.clearTimeout(noteTimer.current);
    noteTimer.current = null;
    if (noteLength(text) > NOTE_MAX) {
      if (alive.current) setNoteState("error");
      return;
    }
    const value = noteToSave(text);
    if (value === wantNote.current) {
      if (alive.current) setNoteState((s) => (s === "error" ? "idle" : s));
      return;
    }
    wantNote.current = value;
    const seq = ++noteSeq.current;
    if (alive.current) setNoteState("saving");
    fns.current
      .saveNote(value)
      .then(() => {
        if (seq !== noteSeq.current) return;
        savedNote.current = value;
        if (alive.current) setNoteState("saved");
        fns.current.onSaved?.();
      })
      .catch(() => {
        if (seq !== noteSeq.current) return;
        wantNote.current = savedNote.current;
        if (alive.current) setNoteState("error");
      });
  }, []);

  useEffect(() => {
    alive.current = true;
    load()
      .then((r) => {
        if (!alive.current) return;
        wantScore.current = savedScore.current = r.user_score;
        wantNote.current = savedNote.current = r.user_note;
        const text = r.user_score == null ? "" : formatScore(r.user_score);
        scoreTextRef.current = text;
        noteRef.current = r.user_note ?? "";
        setScoreText(text);
        setNote(noteRef.current);
        setLoaded(true);
      })
      .catch(() => alive.current && setLoaded(true));
    return () => {
      // Leaving the page inside the debounce window must not lose the edit.
      const scorePending = scoreTimer.current != null;
      const notePending = noteTimer.current != null;
      alive.current = false;
      if (scorePending) commitScore(scoreTextRef.current, true);
      if (notePending) commitNote(noteRef.current);
    };
    // Loaded once per mount: the parent remounts it for another title.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const onScoreChange = (text: string) => {
    scoreTextRef.current = text;
    setScoreText(text);
    setScoreState("idle");
    if (scoreTimer.current) window.clearTimeout(scoreTimer.current);
    // Typing "8" on the way to "8.5" must not save the 8 at once.
    scoreTimer.current = window.setTimeout(() => commitScore(text, false), SCORE_DEBOUNCE_MS);
  };

  const onNoteChange = (text: string) => {
    noteRef.current = text;
    setNote(text);
    setNoteState("idle");
    if (noteTimer.current) window.clearTimeout(noteTimer.current);
    noteTimer.current = window.setTimeout(() => commitNote(text), NOTE_DEBOUNCE_MS);
  };

  const clearScore = () => {
    scoreTextRef.current = "";
    setScoreText("");
    commitScore("", true);
  };

  const used = noteLength(note);
  const statusText = (s: Save) =>
    s === "saving" ? t("score.saving") : s === "saved" ? t("score.saved") : s === "error" ? t("score.error") : "";

  return (
    <section className="score-note" aria-label={t("score.title")}>
      <div className="score-row">
        <label className="score-label" htmlFor="score-input">
          {t("score.label")}
        </label>
        <input
          id="score-input"
          className="input score-input"
          type="text"
          inputMode="decimal"
          autoComplete="off"
          value={scoreText}
          disabled={!loaded}
          placeholder={t("score.none")}
          aria-invalid={scoreState === "error"}
          onChange={(e) => onScoreChange(e.target.value)}
          onBlur={() => commitScore(scoreText, true)}
          onKeyDown={(e) => {
            if (e.key === "Enter") commitScore(scoreText, true);
          }}
        />
        <span className="score-out-of">{t("score.outOf")}</span>
        {scoreText !== "" && (
          <button type="button" className="btn btn-ghost score-clear" onClick={clearScore}>
            {t("score.clear")}
          </button>
        )}
        <span className={`score-status${scoreState === "error" ? " is-error" : ""}`} role="status" aria-live="polite">
          {scoreState === "error" ? t("score.invalid") : statusText(scoreState)}
        </span>
      </div>
      <label className="score-label" htmlFor="note-input">
        {t("score.noteLabel")}
      </label>
      <textarea
        id="note-input"
        className="input score-note-box"
        rows={3}
        value={note}
        disabled={!loaded}
        placeholder={t("score.notePlaceholder")}
        aria-invalid={noteState === "error"}
        onChange={(e) => onNoteChange(e.target.value)}
        onBlur={() => commitNote(note)}
      />
      <div className="score-foot">
        <span className={`score-status${noteState === "error" ? " is-error" : ""}`} role="status" aria-live="polite">
          {statusText(noteState)}
        </span>
        {used >= NOTE_COUNTER_FROM && (
          <span className={`score-counter${used > NOTE_MAX ? " is-error" : ""}`}>
            {t("score.counter", { used, max: NOTE_MAX })}
          </span>
        )}
      </div>
    </section>
  );
}
