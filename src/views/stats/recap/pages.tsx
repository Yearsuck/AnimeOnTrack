import type { CSSProperties } from "react";
import { useLang, useT } from "../../../i18n";
import { useFormatNumber } from "../../../lib/formatNumber";
import { dateFormat, formatDay } from "../../../lib/intl";
import { resolveCoverUrl } from "../../../lib/posterFallback";
import {
  biggest,
  calendarOf,
  comparedToBefore,
  dayAfter,
  monthColumns,
  nightShare,
  recapType,
  type RecapPage,
} from "../../../lib/recap";
import type { RecapShow, YearRecap } from "../../../types";
import { Count, Cover, Figures, Lead, share, step, Text } from "./parts";
import { genreLabel } from "../../../lib/genreLabel";
import { Icon } from "../../../components/Icon";

const DAY_MONTH = { day: "numeric", month: "long" } as const;

export function RecapPageView({ page, recap }: { page: RecapPage; recap: YearRecap }) {
  switch (page) {
    case "intro":
      return <Intro recap={recap} />;
    case "time":
      return <Time recap={recap} />;
    case "calendar":
      return <Calendar recap={recap} />;
    case "rhythm":
      return <Rhythm recap={recap} />;
    case "marathon":
      return <Marathon recap={recap} />;
    case "shows":
      return <Shows recap={recap} />;
    case "favourite":
      return <Favourite recap={recap} />;
    case "genres":
      return <Genres recap={recap} />;
    case "scored":
      return <Scored recap={recap} />;
    case "finds":
      return <Finds recap={recap} />;
    case "manga":
      return <Manga recap={recap} />;
    case "type":
      return <Type recap={recap} />;
    case "end":
      return null;
  }
}

function Intro({ recap }: { recap: YearRecap }) {
  const t = useT();
  const covers = recap.covers.map(resolveCoverUrl).filter((c) => c !== null);
  return (
    <>
      <Lead>{t("recap.introLead")}</Lead>
      {/* Every digit is a window onto a cover. */}
      <h2 className="recap-year" aria-label={String(recap.year)}>
        {[...String(recap.year)].map((digit, i) => (
          <span
            key={i}
            aria-hidden="true"
            style={{
              ...step(i + 1),
              backgroundImage: covers.length > 0 ? `url("${covers[i % covers.length]}")` : undefined,
            }}
          >
            {digit}
          </span>
        ))}
      </h2>
      <Text i={7}>{t("recap.introText")}</Text>
    </>
  );
}

function Time({ recap }: { recap: YearRecap }) {
  const t = useT();
  const hours = Math.round(recap.minutes / 60);
  const days = Math.round(hours / 24);
  const compared = comparedToBefore(recap);
  return (
    <>
      <Lead>{t("recap.timeLead", { year: recap.year })}</Lead>
      <p className="recap-huge" style={step(1)}>
        <Count value={hours} />
      </p>
      <p className="recap-big small" style={step(2)}>
        {t("recap.hours", { count: hours })}
      </p>
      {days >= 2 && <Text i={5}>{t("recap.nonStop", { count: days })}</Text>}
      <Figures
        i={7}
        items={[
          [recap.episodes, t("recap.imageEpisodes", { count: recap.episodes })],
          [recap.shows, t("recap.imageShows", { count: recap.shows })],
          [recap.started, t("recap.started", { count: recap.started })],
          [recap.finished, t("recap.finished", { count: recap.finished })],
        ]}
      />
      {compared !== null && (
        <Text i={10}>
          {compared === 0
            ? t("recap.sameAsBefore", { year: recap.year - 1 })
            : t(compared > 0 ? "recap.moreThanBefore" : "recap.lessThanBefore", {
                percent: Math.abs(compared),
                year: recap.year - 1,
              })}
        </Text>
      )}
      {recap.noted > 0 && (
        <p className="recap-note" style={step(12)}>
          {t("recap.noted", { count: recap.noted })}
        </p>
      )}
    </>
  );
}

function Calendar({ recap }: { recap: YearRecap }) {
  const t = useT();
  const { lang } = useLang();
  const { empty, levels } = calendarOf(recap.year, recap.days);
  const month = (i: number, style: "long" | "short") =>
    dateFormat(lang, { month: style }).format(new Date(recap.year, i, 1));
  const best = biggest(recap.months);
  const day = recap.busiest_day;
  const streak = recap.streak_start;
  return (
    <>
      <Lead>{t("recap.calendarLead", { year: recap.year })}</Lead>
      <p className="recap-big" style={step(1)}>
        {t("recap.activeDays", { count: recap.active_days })}
      </p>
      <div className="recap-calendar" aria-hidden="true" style={{ "--weeks": Math.ceil((empty + levels.length) / 7) } as CSSProperties}>
        <div className="recap-cells">
          {Array.from({ length: empty }, (_, i) => (
            <i key={`e${i}`} className="none" />
          ))}
          {levels.map((level, i) => (
            <i key={i} data-level={level} style={step(Math.floor((i + empty) / 7) / 4 + 2)} />
          ))}
        </div>
        <div className="recap-cell-months">
          {monthColumns(recap.year, empty).map((column, m) => (
            <span key={m} style={{ gridColumn: column + 1 }}>
              {month(m, "short")}
            </span>
          ))}
        </div>
      </div>
      <ul className="recap-facts">
        <li style={step(16)}>
          <span>{t("recap.monthsLead")}</span>
          <strong>{month(best, "long")}</strong>
          <span>{t("recap.episodes", { count: recap.months[best] })}</span>
        </li>
        {streak && recap.longest_streak >= 2 && (
          <li style={step(18)}>
            <span>{t("recap.streakLead")}</span>
            <strong>{t("recap.streakDays", { count: recap.longest_streak })}</strong>
            <span>
              {t("recap.fromTo", {
                from: formatDay(streak, lang, DAY_MONTH),
                to: formatDay(dayAfter(streak, recap.longest_streak - 1), lang, DAY_MONTH),
              })}
            </span>
          </li>
        )}
        {day && (
          <li style={step(20)}>
            <span>{t("recap.dayLead")}</span>
            <strong>{formatDay(day.day, lang, DAY_MONTH)}</strong>
            <span>{t("recap.episodes", { count: day.episodes })}</span>
          </li>
        )}
      </ul>
    </>
  );
}

function Rhythm({ recap }: { recap: YearRecap }) {
  const t = useT();
  const { lang } = useLang();
  // 1 January 2024 was a Monday.
  const weekday = (i: number, style: "long" | "narrow") =>
    dateFormat(lang, { weekday: style }).format(new Date(2024, 0, 1 + i));
  const best = biggest(recap.weekdays);
  const max = recap.weekdays[best];
  const hour = recap.hours.length > 0 ? biggest(recap.hours) : null;
  return (
    <>
      <Lead>{t("recap.rhythmLead")}</Lead>
      <p className="recap-big" style={step(1)}>
        {weekday(best, "long")}
      </p>
      <div className="recap-rhythm">
        <ol className="recap-bars">
          {recap.weekdays.map((n, i) => (
            <li
              key={i}
              className={i === best ? "best" : undefined}
              style={{ ...step(i + 2), ...share(n, max) }}
              aria-label={`${weekday(i, "long")}: ${t("recap.episodes", { count: n })}`}
            >
              <i>
                <b />
              </i>
              <span aria-hidden="true">{weekday(i, "narrow")}</span>
            </li>
          ))}
        </ol>
        {hour !== null && <Clock hours={recap.hours} best={hour} />}
      </div>
      {hour !== null && (
        <Text i={12}>
          {t("recap.hourText", { hour })}
          {nightShare(recap.hours) >= 0.2 && ` ${t("recap.nightText")}`}
        </Text>
      )}
    </>
  );
}

/** The day as a clock of 24 hours: midnight on top, a ray for each hour. */
function Clock({ hours, best }: { hours: number[]; best: number }) {
  const max = hours[best];
  return (
    <svg className="recap-clock" viewBox="-92 -92 184 184" aria-hidden="true" style={step(6)}>
      <circle r="34" />
      {hours.map((n, h) => (
        <g key={h} transform={`rotate(${h * 15})`}>
          <rect
            className={h === best ? "best" : undefined}
            x="-4.5"
            y={-(42 + (n / max) * 48)}
            width="9"
            height={2 + (n / max) * 48}
            rx="3"
            style={step(6 + h / 3)}
          />
        </g>
      ))}
      {[0, 6, 12, 18].map((h) => {
        const angle = (h * Math.PI) / 12;
        return (
          <text key={h} x={Math.sin(angle) * 22} y={-Math.cos(angle) * 22 + 4}>
            {h}
          </text>
        );
      })}
    </svg>
  );
}

function Marathon({ recap }: { recap: YearRecap }) {
  const t = useT();
  const { lang } = useLang();
  const marathon = recap.marathon;
  if (!marathon) return null;
  return (
    <div className="recap-split">
      <Cover url={marathon.cover_url} className="recap-cover hero" i={1} />
      <div className="recap-split-side">
        <Lead>{t("recap.marathonLead", { day: formatDay(marathon.day, lang, DAY_MONTH) })}</Lead>
        <p className="recap-huge" style={step(2)}>
          <Count value={marathon.episodes} />
        </p>
        <Text i={4}>{t("recap.marathonText", { count: marathon.episodes })}</Text>
        <p className="recap-title" style={step(5)}>
          {marathon.title}
        </p>
      </div>
    </div>
  );
}

/** From the last one to the first: the winner comes in at the end. */
function Ranking({ shows, lead, count }: { shows: RecapShow[]; lead: string; count: (n: number) => string }) {
  const [first, ...rest] = shows;
  return (
    <>
      <Lead>{lead}</Lead>
      <div className="recap-ranking">
        <div className="recap-first" style={step(rest.length * 3 + 5)}>
          <Cover url={first.cover_url} className="recap-cover big" />
          <strong>{first.title}</strong>
          <span>{count(first.count)}</span>
        </div>
        {rest.length > 0 && (
          <ol start={2}>
            {rest.map((show, i) => (
              <li key={i} style={step((rest.length - i) * 3)}>
                <b>{i + 2}</b>
                <Cover url={show.cover_url} className="recap-cover" />
                <span className="recap-show">
                  <strong>{show.title}</strong>
                  <span>{count(show.count)}</span>
                </span>
              </li>
            ))}
          </ol>
        )}
      </div>
    </>
  );
}

function Shows({ recap }: { recap: YearRecap }) {
  const t = useT();
  return <Ranking shows={recap.top} lead={t("recap.showsLead")} count={(n) => t("recap.episodes", { count: n })} />;
}

function Manga({ recap }: { recap: YearRecap }) {
  const t = useT();
  return (
    <Ranking
      shows={recap.top_manga}
      lead={t("recap.mangaLead", { count: recap.chapters })}
      count={(n) => t("recap.chapters", { count: n })}
    />
  );
}

function Favourite({ recap }: { recap: YearRecap }) {
  const t = useT();
  const { lang } = useLang();
  const show = recap.top[0];
  const more = recap.favourite;
  if (!more) return null;
  const hours = Math.round(show.minutes / 60);
  return (
    <div className="recap-split">
      <Cover url={show.cover_url} className="recap-cover hero" i={1} />
      <div className="recap-split-side">
        <Lead>{t("recap.favouriteLead", { year: recap.year })}</Lead>
        <p className="recap-title large" style={step(2)}>
          {show.title}
        </p>
        <Figures
          i={4}
          items={[
            [show.count, t("recap.imageEpisodes", { count: show.count })],
            [hours, t("recap.hoursShort", { count: hours })],
            [more.days, t("recap.daysShort", { count: more.days })],
          ]}
        />
        {more.days > 1 && (
          <Text i={7}>
            {t("recap.favouriteText", {
              from: formatDay(more.first_day, lang, DAY_MONTH),
              to: formatDay(more.last_day, lang, DAY_MONTH),
            })}
          </Text>
        )}
        <Text i={8}>
          {t("recap.favouriteShare", { percent: Math.max(1, Math.round((show.count / recap.episodes) * 100)) })}
        </Text>
      </div>
    </div>
  );
}

function Genres({ recap }: { recap: YearRecap }) {
  const t = useT();
  const max = recap.genres[0].episodes;
  return (
    <>
      <Lead>{t("recap.genresLead")}</Lead>
      <p className="recap-big" style={step(1)}>
        {genreLabel(t, recap.genres[0].genre)}
      </p>
      <ol className="recap-genres">
        {recap.genres.map((g, i) => (
          <li key={g.genre} style={{ ...step(i * 1.5 + 2), ...share(g.episodes, max) }}>
            <i>
              <b />
            </i>
            <span>{genreLabel(t, g.genre)}</span>
            <span>{t("recap.episodes", { count: g.episodes })}</span>
          </li>
        ))}
      </ol>
      {recap.genre_count > recap.genres.length && (
        <Text i={11}>{t("recap.genresText", { count: recap.genre_count })}</Text>
      )}
    </>
  );
}

function Scored({ recap }: { recap: YearRecap }) {
  const t = useT();
  const format = useFormatNumber();
  return (
    <>
      <Lead>{t("recap.scoredLead")}</Lead>
      <ol className="recap-podium">
        {recap.best_scored.map((show, i) => (
          <li key={i} style={step((recap.best_scored.length - i) * 4)} data-place={i + 1}>
            <Cover url={show.cover_url} className="recap-cover" />
            <b><Icon name="star" /> {format(show.score)}</b>
            <strong>{show.title}</strong>
          </li>
        ))}
      </ol>
    </>
  );
}

function Finds({ recap }: { recap: YearRecap }) {
  const t = useT();
  const format = useFormatNumber();
  const { oldest, gem, studio } = recap;
  return (
    <>
      <Lead>{t("recap.findsLead")}</Lead>
      <ul className="recap-finds">
        {oldest && (
          <li style={step(2)}>
            <Cover url={oldest.cover_url} className="recap-cover" />
            <span>{t("recap.oldestLead")}</span>
            <strong>{oldest.title}</strong>
            <span>{t("recap.oldestText", { year: oldest.value })}</span>
          </li>
        )}
        {gem && (
          <li style={step(5)}>
            <Cover url={gem.cover_url} className="recap-cover" />
            <span>{t("recap.gemLead")}</span>
            <strong>{gem.title}</strong>
            <span>{t("recap.gemText", { people: format(gem.value) })}</span>
          </li>
        )}
        {studio && (
          <li style={step(8)}>
            <span className="recap-cover initial" aria-hidden="true">
              {studio.name.slice(0, 1)}
            </span>
            <span>{t("recap.studioLead")}</span>
            <strong>{studio.name}</strong>
            <span>{t("recap.studioText", { count: studio.episodes, shows: studio.shows })}</span>
          </li>
        )}
      </ul>
    </>
  );
}

function Type({ recap }: { recap: YearRecap }) {
  const t = useT();
  const type = recapType(recap);
  return (
    <div className="recap-type">
      <Lead i={2}>{t("recap.typeLead")}</Lead>
      <p className="recap-big" style={step(5)}>
        {t(`recap.type.${type}`)}
      </p>
      <Text i={9}>
        {t(`recap.typeText.${type}`, {
          count:
            type === "night"
              ? Math.round(nightShare(recap.hours) * 100)
              : type === "marathon"
                ? (recap.marathon?.episodes ?? 0)
                : type === "constant"
                  ? recap.active_days
                  : type === "loyal"
                    ? (recap.top[0]?.count ?? 0)
                    : type === "explorer"
                      ? recap.shows
                      : recap.chapters,
          title: recap.top[0]?.title ?? "",
        })}
      </Text>
    </div>
  );
}
