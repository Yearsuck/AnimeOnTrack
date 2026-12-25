import { useCallback, useEffect, useId, useRef, useState } from "react";
import type { UserReview } from "../api";
import { useT } from "../i18n";
import { inOrder } from "../lib/inOrder";
import { NOTE_COUNTER_FROM, NOTE_MAX, noteLength, noteToSave } from "../lib/userScore";
import { Icon } from "./Icon";
import { ScoreSteps } from "./ScoreSteps";
import "../styles/score.css";

type Save = "idle" | "saving" | "saved" | "error";

const SCORE_DEBOUNCE_MS = 500;
const NOTE_DEBOUNCE_MS = 800;

/**
 * The user's own score (half steps) and note for one title. Loads the stored
 * values itself; the parent keys it by title id so a different title remounts it.
 * The box of the note only shows when there is one, or once asked for.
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
  const id = useId();
  const [score, setScore] = useState<number | null>(null);
  const [note, setNote] = useState("");
  const [writing, setWriting] = useState(false);
  const boxRef = useRef<HTMLTextAreaElement>(null);
  const [loaded, setLoaded] = useState(false);
  const [scoreState, setScoreState] = useState<Save>("idle");
  const [noteState, setNoteState] = useState<Save>("idle");
  // The latest of each, so a flush on unmount sees what the user did last.
  const scoreRef = useRef<number | null>(null);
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

  const commitScore = useCallback((next: number | null) => {
    if (scoreTimer.current) window.clearTimeout(scoreTimer.current);
    scoreTimer.current = null;
    if (next === wantScore.current) {
      if (alive.current) setScoreState((s) => (s === "error" ? "idle" : s));
      return;
    }
    wantScore.current = next;
    const seq = ++scoreSeq.current;
    if (alive.current) setScoreState("saving");
    inOrder(() => fns.current.saveScore(next))
      .then(() => {
        if (seq !== scoreSeq.current) return;
        savedScore.current = next;
        if (alive.current) setScoreState("saved");
        fns.current.onSaved?.();
      })
      .catch(() => {
        if (seq !== scoreSeq.current) return;
        wantScore.current = savedScore.current;
        // Another one is already being picked: it says how it goes.
        if (!alive.current || scoreTimer.current) return;
        scoreRef.current = savedScore.current;
        setScore(savedScore.current);
        setScoreState("error");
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
    inOrder(() => fns.current.saveNote(value))
      .then(() => {
        if (seq !== noteSeq.current) return;
        savedNote.current = value;
        if (alive.current) {
          setNoteState("saved");
          // Emptied, and the user is somewhere else by now.
          if (value === null && document.activeElement !== boxRef.current) setWriting(false);
        }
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
    // After what the page of before may have left saving.
    inOrder(load)
      .then((r) => {
        if (!alive.current) return;
        wantScore.current = savedScore.current = r.user_score;
        wantNote.current = savedNote.current = r.user_note;
        scoreRef.current = r.user_score;
        noteRef.current = r.user_note ?? "";
        setScore(r.user_score);
        setNote(noteRef.current);
        setWriting(noteRef.current !== "");
        setLoaded(true);
      })
      .catch(() => alive.current && setLoaded(true));
    return () => {
      // Leaving the page inside the debounce window must not lose the edit.
      const scorePending = scoreTimer.current != null;
      const notePending = noteTimer.current != null;
      alive.current = false;
      if (scorePending) commitScore(scoreRef.current);
      if (notePending) commitNote(noteRef.current);
    };
    // Loaded once per mount: the parent remounts it for another title.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const rate = (next: number | null) => {
    scoreRef.current = next;
    setScore(next);
    setScoreState("idle");
    if (scoreTimer.current) window.clearTimeout(scoreTimer.current);
    // The arrows walk through the scores: only the one they stop at is saved.
    scoreTimer.current = window.setTimeout(() => commitScore(next), SCORE_DEBOUNCE_MS);
  };

  const onNoteChange = (text: string) => {
    noteRef.current = text;
    setNote(text);
    setNoteState("idle");
    if (noteTimer.current) window.clearTimeout(noteTimer.current);
    noteTimer.current = window.setTimeout(() => commitNote(text), NOTE_DEBOUNCE_MS);
  };

  const used = noteLength(note);
  const statusText = (s: Save) =>
    s === "saving" ? t("score.saving") : s === "saved" ? t("score.saved") : s === "error" ? t("score.error") : "";

  return (
    <section className="score-note" aria-label={t("score.title")}>
      <div className="score-row">
        <ScoreSteps name={`${id}-score`} value={score} onChange={rate} halves disabled={!loaded} />
        {score !== null && (
          <button type="button" className="btn-text score-clear" onClick={() => rate(null)}>
            {t("score.clear")}
          </button>
        )}
        <span className={`score-status${scoreState === "error" ? " is-error" : ""}`} role="status" aria-live="polite">
          {statusText(scoreState)}
        </span>
      </div>
      {!writing && loaded && (
        <button type="button" className="btn-text score-write" onClick={() => setWriting(true)}>
          <Icon name="comment" /> {t("score.noteAdd")}
        </button>
      )}
      {writing && (
        <>
          <label className="score-label" htmlFor={`${id}-note`}>
            {t("score.noteLabel")}
          </label>
          <textarea
            id={`${id}-note`}
            ref={boxRef}
            className="input score-note-box"
            rows={2}
            // Asked for with the button, and still empty: it is where the user goes on.
            autoFocus={note === ""}
            value={note}
            placeholder={t("score.notePlaceholder")}
            aria-invalid={noteState === "error"}
            onChange={(e) => onNoteChange(e.target.value)}
            onBlur={() => {
              commitNote(note);
              // One that had something stays until that is gone for good: it says how the saving goes.
              if (note.trim() === "" && savedNote.current === null) setWriting(false);
            }}
          />
          {(noteState !== "idle" || used >= NOTE_COUNTER_FROM) && (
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
          )}
        </>
      )}
    </section>
  );
}
