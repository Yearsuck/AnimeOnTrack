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
    // Opening and credits of this page's episode, from the app, and the frame that has the video.
    var skip = null, player = null;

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
    // The page this window was on already: loaded again, not come back to after another episode.
    var again = arrive(state.page);

    function arrive(where) {
      var all = kept(), same = all.last === where;
      if (!same) keep(all, where);
      return same;
    }
    function keep(all, where) {
      all.last = where;
      try { sessionStorage.setItem(NAME, JSON.stringify(all)); } catch (e) {}
    }

    function follow() {
      var now = page(location.href);
      if (now === state.page) return;
      before = state.d && Date.now() - askedAt > 10000 ? { t: state.t, d: state.d } : null;
      state = { page: now, t: 0, d: 0 };
      saved = savedFor(now);
      again = arrive(now);
      skip = null;
    }

    window.__aotProgress = {
      read: function () {
        follow();
        return state.d ? { url: location.href, t: state.t, d: state.d } : null;
      },
      skip: function (shown, times) {
        follow();
        if (page(shown) !== state.page) return;
        skip = times;
        if (player) player.postMessage({ aot: "skip", times: skip }, "*");
      }
    };

    // The key works wherever the focus is: the player only hears it inside its own frame.
    window.addEventListener("keydown", function (e) {
      if (player && player !== window && skipKey(e)) player.postMessage({ aot: "press" }, "*");
    }, true);

    window.addEventListener("message", function (e) {
      var m = e.data;
      if (!m || m.aot !== "video" || !number(m.t) || !number(m.d)) return;
      follow();
      if (e.source) player = e.source;
      // Each time, for a player that was changed or loaded again.
      if (skip && e.source) e.source.postMessage({ aot: "skip", times: skip }, "*");
      // The first sight of a video: tell its frame where it was left, in this window or before.
      if (m.ask) {
        askedAt = Date.now();
        before = null;
        var at = state.d ? state : saved;
        // A finished one starts over; the app only keeps positions before the end. Changing server
        // or loading again during the credits is not finishing.
        if (at && at !== first && at.t >= (at === state || again ? at.d - 30 : at.d * 0.92)) at = null;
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
      keep(all, state.page);
    });
  }

  // Every frame, the page of the window too: the video it holds, if any.
  var asked = null, askedFor = "", askedOn = 0, resume = null;
  window.addEventListener("message", function (e) {
    var m = e.data;
    if (e.source !== window.top || !m) return;
    if (m.aot === "skip" && m.times && Array.isArray(m.times.segments) && m.times.labels) offer(m.times);
    if (m.aot === "press") press();
    if (m.aot !== "resume" || !number(m.t) || !number(m.d)) return;
    resume = m;
  });

  function longest() {
    var best = null, all = document.getElementsByTagName("video");
    for (var i = 0; i < all.length; i++)
      if (isFinite(all[i].duration) && all[i].duration >= MIN_SECONDS && (!best || all[i].duration > best.duration)) best = all[i];
    return best;
  }

  function sourceOf(video) { return video.currentSrc || video.src; }

  function tell(video, ask) {
    window.top.postMessage({ aot: "video", t: video.currentTime, d: video.duration, ask: !!ask }, "*");
  }

  setInterval(function () {
    var video = longest();
    if (!video) return;
    // Some players change server or episode in the same element.
    if (asked !== video || askedFor !== sourceOf(video)) {
      asked = video;
      askedFor = sourceOf(video);
      askedOn = Date.now();
      resume = null;
      skipped = {};
      undo = null;
      if (button) hide();
      times = null;
      tell(video, true);
      return;
    }
    // Once it plays: a player that waits for its button goes back to 0 when it is pressed.
    if (resume && !video.paused && video.currentTime > 0) {
      var at = resume;
      resume = null;
      // Not when the player or the viewer already moved it, nor for another cut of the episode.
      var same = Math.abs(video.duration - at.d) < Math.max(30, at.d * 0.03);
      if (same && video.currentTime < 20 && at.t > 60 && at.t < at.d) {
        video.currentTime = Math.max(0, at.t - 5);
        return;
      }
    }
    if (!video.paused && video.currentTime > 0) tell(video);
  }, 2000);

  // "Skip the opening", over the video. A click on it must not reach the page: the traps of the ads
  // wait for any, and players pause on one.
  var times = null, skipped = {}, undo = null;
  var button = null, shown = null, shownAt = 0, movedAt = 0, watching = false;
  // Nearly every opening lasts 90 seconds.
  var JUMP = 85;

  function offer(t) {
    times = t;
    if (watching) return;
    watching = true;
    window.addEventListener("pointermove", function () { movedAt = Date.now(); }, true);
    window.addEventListener("keydown", function (e) {
      if (!skipKey(e) || !press()) return;
      e.preventDefault();
      e.stopImmediatePropagation();
    }, true);
    setInterval(watch, 500);
  }

  function skipKey(e) {
    if ((e.key !== "s" && e.key !== "S") || e.ctrlKey || e.altKey || e.metaKey || e.repeat) return false;
    var at = e.target || {};
    return !/^(INPUT|TEXTAREA|SELECT)$/.test(at.tagName || "") && !at.isContentEditable;
  }

  // The times were taken on a video that may last a bit more or less than this one, and nobody
  // knows at which end the difference is: only the part that is the opening either way.
  function current(video) {
    for (var i = 0; i < times.segments.length; i++) {
      var s = times.segments[i], off = video.duration - s.length;
      if (!(Math.abs(off) <= 30)) continue;
      // Not checked yet against the times of a video like this one.
      if (Math.abs(off) > 2 && !times.checked) continue;
      var from = s.start + Math.max(0, off), to = s.end + Math.min(0, off);
      if (Math.abs(off) <= 2) from = s.start, to = s.end;
      // Nothing after it: the app asks whether it was watched instead.
      if (to > video.duration - 5 || to - from < 5) continue;
      if (video.currentTime >= from && video.currentTime < to - 3) return { kind: s.kind, to: to, mixed: s.mixed };
    }
    return null;
  }

  // What the button would do now: go back after a skip nobody asked for, skip, or jump ahead
  // in an episode that nobody has timed.
  function action(video) {
    if (undo && Date.now() - undo.on < 8000) return undo;
    undo = null;
    var s = current(video);
    if (s) return s;
    var untimed = times.checked && times.labels.jump && !times.segments.some(function (x) { return x.kind === "op"; });
    if (untimed && !skipped.jump && video.currentTime > 3 && video.currentTime < Math.min(600, video.duration * 0.4))
      return { kind: "jump", to: video.currentTime + JUMP };
    return null;
  }

  function watch() {
    var video = asked;
    // Taken off the page, or changed to another episode that the times are not for.
    if (!times || !video || !video.isConnected || sourceOf(video) !== askedFor) return hide();
    var s = video.seeking ? null : action(video);
    // The credits or the opening over a scene are left to the viewer.
    if (s && times.auto && !s.mixed && (s.kind === "op" || s.kind === "ed" || s.kind === "recap") && !skipped[s.kind]) {
      // Going on from the saved minute comes first.
      if (video.paused || resume || Date.now() - askedOn < 2500) return;
      skipped[s.kind] = true;
      undo = { kind: "back", to: video.currentTime, on: Date.now() };
      video.currentTime = s.to;
      s = times.labels.back ? undo : null;
    }
    if (!s) return hide();
    if (shown !== s.kind) {
      shown = s.kind;
      shownAt = Date.now();
      place(String(times.labels[s.kind] || "") + " (S)");
    }
    // Leaves the picture alone after a while, and comes back with the pointer. The jump is a guess:
    // only with the pointer.
    var moved = Date.now() - movedAt < 3000;
    var seen = moved || (s.kind !== "jump" && (video.paused || Date.now() - shownAt < 12000));
    set("opacity", seen ? "1" : "0");
    set("pointer-events", seen ? "auto" : "none");
  }

  // The button or its key.
  function press() {
    var s = shown && times && asked && action(asked);
    if (!s) return false;
    if (s === undo) undo = null;
    else if (s.kind === "jump") skipped.jump = true;
    asked.currentTime = s.to;
    hide();
    return true;
  }

  function set(name, value) { button.style.setProperty(name, value, "important"); }

  function place(label) {
    if (!button) {
      button = document.createElement("button");
      button.type = "button";
      // The browser's top layer: over the player, its ads and a video in full screen.
      if (button.showPopover) button.setAttribute("popover", "manual");
      var look = {
        all: "initial", position: "fixed", inset: "auto 4% 16% auto", margin: "0", "z-index": "2147483647",
        padding: "11px 20px", border: "1px solid rgba(255,255,255,.55)", "border-radius": "8px",
        background: "rgba(18,18,20,.86)", color: "#fff", cursor: "pointer", display: "block",
        font: "600 15px/1.2 system-ui, sans-serif", "box-shadow": "0 4px 18px rgba(0,0,0,.45)",
        opacity: "0", transition: "opacity 180ms cubic-bezier(.23,1,.32,1)"
      };
      for (var k in look) set(k, look[k]);
    }
    button.textContent = label;
    raise();
  }

  // Again when full screen changes: the last one in the top layer is the one on top.
  function raise() {
    if (!button || !shown) return;
    try {
      if (button.showPopover) {
        if (!button.isConnected) document.documentElement.appendChild(button);
        else button.hidePopover();
        button.showPopover();
      } else (document.fullscreenElement || document.documentElement).appendChild(button);
    } catch (e) {}
  }
  document.addEventListener("fullscreenchange", raise);

  function hide() {
    shown = null;
    if (button && button.isConnected) button.remove();
  }

  ["pointerdown", "mousedown", "pointerup", "mouseup", "touchstart", "touchend", "click", "dblclick"].forEach(function (type) {
    window.addEventListener(type, function (e) {
      if (!button || !shown || e.composedPath()[0] !== button) return;
      e.stopImmediatePropagation();
      if (type !== "click") return;
      press();
      hide();
    }, true);
  });
})(__SAVED__);
