// Runs in every frame of the viewer windows. The video is usually in an iframe of another site, so
// each frame finds its own and tells the page of the window, where the app reads it.
(function (saved) {
  if (window.__aotProgress) return;
  // Challenge pages look for anything unusual; nothing to watch there anyway.
  if (/(^|\.)(challenges\.cloudflare\.com|hcaptcha\.com|recaptcha\.net|google\.com)$/.test(location.hostname)) return;
  // Shorter than this is an ad or a trailer.
  var MIN_SECONDS = 300;

  function number(x) { return typeof x === "number" && isFinite(x) && x >= 0; }
  // The page, whatever mirror of the site serves it.
  function page(url) { var a = new URL(url); return a.pathname.replace(/\/+$/, "") + a.search; }

  if (window === window.top) keepPosition();
  else window.__aotProgress = {};

  // The page of the window: keeps the last position its frames reported.
  function keepPosition() {
    var NAME = "aot-watch";
    var state = { page: page(location.href), t: 0, d: 0 };
    // Position of the episode before, when the page changed to another without loading again: its
    // video can go on reporting for a moment.
    var before = null, askedAt = 0;

    // What this window has seen of each page, over a reload or another episode in between: newer
    // than what the app knew when it opened the window.
    function kept() {
      try {
        var all = JSON.parse(sessionStorage.getItem(NAME) || "{}");
        return all && typeof all === "object" ? all : {};
      } catch (e) { return {}; }
    }
    function savedFor(where) {
      var k = kept()[where];
      if (k && number(k.t) && number(k.d)) return k;
      return first && page(first.url) === where ? first : null;
    }
    var first = saved;
    saved = savedFor(state.page);

    function follow() {
      var now = page(location.href);
      if (now === state.page) return;
      before = state.d && Date.now() - askedAt > 10000 ? { t: state.t, d: state.d } : null;
      state = { page: now, t: 0, d: 0 };
      saved = savedFor(now);
    }

    window.__aotProgress = {
      read: function () {
        follow();
        return state.d ? { url: location.href, t: state.t, d: state.d } : null;
      }
    };

    window.addEventListener("message", function (e) {
      var m = e.data;
      if (!m || m.aot !== "video" || !number(m.t) || !number(m.d)) return;
      follow();
      // The first sight of a video: tell its frame where it was left, in this window or before.
      if (m.ask) {
        askedAt = Date.now();
        before = null;
        var at = state.d ? state : saved;
        if (at && m.d >= MIN_SECONDS && e.source) e.source.postMessage({ aot: "resume", t: at.t, d: at.d }, "*");
        return;
      }
      if (before && Math.abs(m.d - before.d) < 0.5 && m.t >= before.t - 30) return;
      before = null;
      state.t = m.t;
      state.d = m.d;
      // Barely started: a reload that did not resume must not lose the minute it had.
      if (m.t < 60 && saved) return;
      var all = kept();
      all[state.page] = { t: m.t, d: m.d };
      try { sessionStorage.setItem(NAME, JSON.stringify(all)); } catch (e) {}
    });
  }

  // Every frame, the page of the window too: the video it holds, if any.
  var asked = null, askedFor = "", resume = null;
  window.addEventListener("message", function (e) {
    var m = e.data;
    if (e.source !== window.top || !m || m.aot !== "resume" || !number(m.t) || !number(m.d)) return;
    resume = m;
  });

  function longest() {
    var best = null, all = document.getElementsByTagName("video");
    for (var i = 0; i < all.length; i++)
      if (isFinite(all[i].duration) && all[i].duration >= MIN_SECONDS && (!best || all[i].duration > best.duration)) best = all[i];
    return best;
  }

  function tell(video, ask) {
    window.top.postMessage({ aot: "video", t: video.currentTime, d: video.duration, ask: !!ask }, "*");
  }

  setInterval(function () {
    var video = longest();
    if (!video) return;
    // Some players change server or episode in the same element.
    var source = video.currentSrc || video.src;
    if (asked !== video || askedFor !== source) {
      asked = video;
      askedFor = source;
      resume = null;
      tell(video, true);
      return;
    }
    if (resume) {
      var at = resume;
      resume = null;
      // Not when the player or the viewer already moved it, nor for another cut of the episode.
      var same = Math.abs(video.duration - at.d) < Math.max(30, at.d * 0.03);
      if (same && video.currentTime < 20 && at.t > 60 && at.t < at.d * 0.92) {
        video.currentTime = Math.max(0, at.t - 5);
        return;
      }
    }
    if (!video.paused && video.currentTime > 0) tell(video);
  }, 2000);
})(__SAVED__);
