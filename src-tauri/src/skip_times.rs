//! Where the opening, the recap and the credits of an episode are, from AniSkip
//! (https://api.aniskip.com, times sent in by viewers). It takes MyAnimeList ids, which ani.zip
//! gives for an AniList id. Only those ids and the episode number leave the computer.

#![cfg_attr(mobile, allow(dead_code))]

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    /// `op`, `ed` or `recap`.
    pub kind: String,
    pub start: f64,
    pub end: f64,
    /// Length of the video it was timed on.
    pub length: f64,
    /// The opening or the credits run over a scene: offered, never skipped alone.
    #[serde(default)]
    pub mixed: bool,
}

/// What the viewer does with them (setting `player_skip`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SkipMode {
    Off,
    #[default]
    Button,
    Auto,
}

impl SkipMode {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "off" => Some(Self::Off),
            "button" => Some(Self::Button),
            "auto" => Some(Self::Auto),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Button => "button",
            Self::Auto => "auto",
        }
    }
}

/// The words on the button, in the language of the app.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkipLabels {
    pub op: String,
    pub recap: String,
    pub ed: String,
    /// Going back after an automatic skip.
    #[serde(default)]
    pub back: String,
    /// Jumping ahead in an episode nobody has timed.
    #[serde(default)]
    pub jump: String,
    /// What to do at the end; `{number}` is the episode.
    #[serde(default)]
    pub end: EndLabels,
    /// The page did not open.
    #[serde(default)]
    pub error: ErrorLabels,
}

/// Words of `viewer_error`; `{site}` in the title is the site.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ErrorLabels {
    pub title: String,
    pub text: String,
    pub retry: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EndLabels {
    pub title: String,
    pub next: String,
    pub seen: String,
    pub no: String,
}

/// Hands the question at the end of the episode to the window's page. `from`: second from which it
/// shows; `auto_from`: second from which it answers itself after a countdown.
pub fn end_script(shown: &str, number: &str, next: Option<&str>, from: f64, auto_from: Option<f64>) -> Option<String> {
    let labels = LABELS.lock().unwrap_or_else(|e| e.into_inner()).clone()?.end;
    let end = serde_json::json!({
        "number": number, "next": next, "from": from, "autoFrom": auto_from, "labels": labels,
    });
    let shown = serde_json::to_string(shown).ok()?;
    Some(format!("(function(){{var p=window.__aotProgress;if(p&&p.end)p.end({shown},{end})}})()"))
}

/// The button's words, as the app last opened an episode with them: a language of its own for each
/// window is not worth passing them down to it. `None` until then.
static LABELS: std::sync::Mutex<Option<SkipLabels>> = std::sync::Mutex::new(None);

pub fn set_labels(labels: SkipLabels) {
    *LABELS.lock().unwrap_or_else(|e| e.into_inner()) = Some(labels);
}

#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
pub fn error_labels() -> Option<ErrorLabels> {
    LABELS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|l| l.error.clone())
}

/// Hands the segments to the window's page (`watch_progress.js`), which ignores them when it has
/// moved on from `shown`. `checked`: they were asked for a video of this length, and there is
/// nothing better. `verified`: AniSkip did answer that; otherwise times of another length are only
/// offered.
pub fn script_for(shown: &str, segments: &[Segment], mode: SkipMode, checked: bool, verified: bool) -> Option<String> {
    let labels = LABELS.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
    let skip = serde_json::json!({ "segments": segments, "labels": labels, "auto": mode == SkipMode::Auto, "checked": checked, "verified": verified });
    let shown = serde_json::to_string(shown).ok()?;
    Some(format!("(function(){{var p=window.__aotProgress;if(p&&p.skip)p.skip({shown},{skip})}})()"))
}

/// The credits run to the end of the video: from their start on, the episode is over.
pub fn credits_start(segments: &[Segment], duration: f64) -> Option<f64> {
    segments
        .iter()
        .find(|s| s.kind == "ed" && !s.mixed && s.start > duration * 0.6 && s.end > duration - 60.0 && fits(s, duration))
        .map(|s| s.start)
}

/// From when the next episode can start by itself: with the credits when nothing comes after them,
/// else as close to the end as the 5 seconds of its count allow.
pub fn auto_next_from(segments: &[Segment], duration: f64) -> f64 {
    let nothing_after = |s: &&Segment| s.kind == "ed" && s.end > duration - 10.0;
    match credits_start(segments, duration) {
        Some(at) if segments.iter().any(|s| nothing_after(&s)) => at,
        _ => duration - 7.0,
    }
}

/// Times taken on another cut of the episode would skip part of the story.
pub fn fits(segment: &Segment, duration: f64) -> bool {
    (segment.length - duration).abs() <= 30.0
}

/// The best of two answers for a video of `duration`, each kind once: the one taken on the video
/// most like it (AniSkip does not always answer with that one), of two alike the one asked for its
/// length.
pub fn best_for(exact: &[Segment], general: &[Segment], duration: f64) -> Vec<Segment> {
    let off = |s: &Segment| (s.length - duration).abs();
    let mut best: Vec<Segment> = Vec::new();
    for s in exact.iter().chain(general).filter(|s| fits(s, duration)) {
        match best.iter_mut().find(|b| b.kind == s.kind) {
            Some(b) if off(s) + 1.0 < off(b) => *b = s.clone(),
            Some(_) => {}
            None => best.push(s.clone()),
        }
    }
    best
}

/// How long an answer is good for. The credits are often sent in before the opening: an episode
/// without one is asked again the same day.
pub fn good_for_secs(segments: &[Segment]) -> i64 {
    const HOUR: i64 = 60 * 60;
    if segments.iter().any(|s| s.kind == "op") { 7 * 24 * HOUR } else { 6 * HOUR }
}

fn parse(body: &str) -> Result<Vec<Segment>> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Interval {
        start_time: f64,
        end_time: f64,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Found {
        interval: Interval,
        skip_type: String,
        episode_length: f64,
    }
    #[derive(Deserialize)]
    struct Answer {
        #[serde(default)]
        results: Vec<Found>,
    }
    let answer: Answer = serde_json::from_str(body)?;
    let mut segments: Vec<Segment> = Vec::new();
    for found in answer.results {
        let (kind, mixed) = match found.skip_type.as_str() {
            kind @ ("op" | "ed" | "recap") => (kind.to_string(), false),
            "mixed-op" => ("op".to_string(), true),
            "mixed-ed" => ("ed".to_string(), true),
            _ => continue,
        };
        let (start, end, length) = (found.interval.start_time, found.interval.end_time, found.episode_length);
        // Sent in by anyone: a minute or two is an opening, ten are a mistake.
        let sane = start >= 0.0 && end - start >= 5.0 && end - start <= 240.0 && length > 0.0 && end <= length + 5.0;
        if sane {
            segments.push(Segment { kind, start, end, length, mixed });
        }
    }
    // The first of each kind, one with a scene under it only when there is no other.
    segments.sort_by_key(|s| s.mixed);
    let mut seen = std::collections::HashSet::new();
    segments.retain(|s| seen.insert(s.kind.clone()));
    Ok(segments)
}

fn client() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .user_agent(format!("AnimeOnTrack/{}", env!("CARGO_PKG_VERSION")))
        .build()?)
}

const MAX_BODY: usize = 2 * 1024 * 1024;

/// MyAnimeList id of an AniList entry; `None` when ani.zip does not know it.
pub async fn fetch_mal_id(anilist_id: i64) -> Result<Option<i64>> {
    let response = client()?.get(format!("https://api.ani.zip/mappings?anilist_id={anilist_id}")).send().await?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let body = crate::manga::http::read_capped(response.error_for_status()?, MAX_BODY).await?;
    let answer: serde_json::Value = serde_json::from_str(&body)?;
    Ok(answer["mappings"]["mal_id"].as_i64())
}

/// The segments of an episode; empty when nobody has timed it yet. There are several cuts of many
/// episodes, with the opening somewhere else: with the `length` of the video (seconds, 0 for any)
/// AniSkip gives the times taken on one like it.
pub async fn fetch_segments(mal_id: i64, episode: i64, length: i64) -> Result<Vec<Segment>> {
    let url = format!(
        "https://api.aniskip.com/v2/skip-times/{mal_id}/{episode}?types=op&types=ed&types=recap&types=mixed-op&types=mixed-ed&episodeLength={length}"
    );
    let response = client()?.get(url).send().await?;
    let status = response.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        return Ok(Vec::new());
    }
    if !status.is_success() {
        bail!("aniskip answered {status}");
    }
    parse(&crate::manga::http::read_capped(response, MAX_BODY).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn segment(kind: &str, start: f64, end: f64, length: f64) -> Segment {
        Segment { kind: kind.into(), start, end, length, mixed: false }
    }

    #[test]
    fn keeps_sane_segments_and_the_first_of_each_kind() {
        let one = |kind: &str, start: f64, end: f64| {
            format!(r#"{{"interval":{{"startTime":{start},"endTime":{end}}},"skipType":"{kind}","skipId":"x","episodeLength":1420.0}}"#)
        };
        let body = format!(
            r#"{{"found":true,"results":[{},{},{},{},{}],"statusCode":200}}"#,
            one("op", 35.5, 125.5),
            one("op", 300.0, 390.0),
            one("mixed-ed", 1200.0, 1290.0),
            one("recap", 0.0, 900.0),
            one("ed", 1330.0, 1420.0),
        );
        assert_eq!(parse(&body).unwrap(), [segment("op", 35.5, 125.5, 1420.0), segment("ed", 1330.0, 1420.0, 1420.0)]);
        let over_a_scene = format!(r#"{{"results":[{}]}}"#, one("mixed-op", 10.0, 100.0));
        assert_eq!(parse(&over_a_scene).unwrap(), [Segment { mixed: true, ..segment("op", 10.0, 100.0, 1420.0) }]);
        assert!(parse(r#"{"found":false,"results":[]}"#).unwrap().is_empty());
        assert!(parse("<html>").is_err());
    }

    /// Goblin Slayer II, first episode: the cut of 1442 s has the opening a minute later.
    #[test]
    fn the_times_of_a_video_like_this_one_come_first() {
        let general = [segment("op", 118.5, 208.5, 1442.0), segment("ed", 1346.5, 1396.5, 1420.0)];
        let exact = [segment("op", 65.1, 155.1, 1420.0)];
        assert_eq!(best_for(&exact, &general, 1420.5), [exact[0].clone(), general[1].clone()]);
        assert_eq!(best_for(&[], &general, 1440.0), general);
        assert!(best_for(&exact, &general, 1500.0).is_empty());
        assert_eq!(best_for(&exact, &general, 1440.0), general, "the general one is of a video more like this");
    }

    #[test]
    fn an_answer_without_the_opening_is_asked_again_soon() {
        assert!(good_for_secs(&[segment("ed", 1330.0, 1420.0, 1420.0)]) < good_for_secs(&[segment("op", 0.0, 90.0, 1420.0)]));
    }

    #[test]
    fn the_episode_is_over_when_closing_credits_start() {
        let ed = [segment("ed", 1330.0, 1420.0, 1420.0)];
        assert_eq!(credits_start(&ed, 1430.0), Some(1330.0));
        assert_eq!(credits_start(&ed, 1500.0), None, "another cut");
        assert_eq!(auto_next_from(&ed, 1420.0), 1330.0);
        assert_eq!(auto_next_from(&[segment("ed", 1300.0, 1380.0, 1420.0)], 1420.0), 1413.0, "a scene after them");
        assert_eq!(auto_next_from(&[], 1420.0), 1413.0);
        // Real case: credits in the middle, with a long scene after them.
        assert_eq!(credits_start(&[segment("ed", 1055.0, 1134.0, 1421.0)], 1421.0), None);
        assert_eq!(credits_start(&[segment("op", 1330.0, 1420.0, 1420.0)], 1420.0), None);
    }

    #[test]
    fn the_page_gets_the_times_and_the_words() {
        let labels = SkipLabels { op: "A \"b\"</script>".into(), recap: "r".into(), ed: "e".into(), back: "b".into(), jump: "j".into(), end: Default::default(), error: Default::default() };
        set_labels(labels);
        let script = script_for("https://a.example/'\"x", &[segment("op", 1.0, 90.0, 1420.0)], SkipMode::Auto, true, true).unwrap();
        let call = script.split_once("p.skip(").unwrap().1.rsplit_once(")})()").unwrap().0;
        let args: serde_json::Value = serde_json::from_str(&format!("[{call}]")).unwrap();
        assert_eq!(args[0], "https://a.example/'\"x");
        assert_eq!((&args[1]["auto"], &args[1]["segments"][0]["end"]), (&true.into(), &90.0.into()));
        assert_eq!(args[1]["labels"]["op"], "A \"b\"</script>");
    }

    #[test]
    fn modes_round_trip() {
        for mode in [SkipMode::Off, SkipMode::Button, SkipMode::Auto] {
            assert_eq!(SkipMode::parse(mode.as_str()), Some(mode));
        }
        assert_eq!(SkipMode::parse("x"), None);
    }

    #[tokio::test]
    #[ignore = "network"]
    async fn live_segments() {
        let mal = fetch_mal_id(101280).await.unwrap().unwrap();
        println!("{mal} {:?}", fetch_segments(mal, 2, 0).await.unwrap());
    }

    /// Goblin Slayer II, first episode: two cuts, the opening somewhere else in each.
    #[tokio::test]
    #[ignore = "network"]
    async fn live_two_cuts() {
        for length in [0, 1420, 1442] {
            println!("{length}: {:?}", fetch_segments(47160, 1, length).await.unwrap());
        }
    }
}
