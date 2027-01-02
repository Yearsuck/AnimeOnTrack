// Runs in every frame of the viewer windows. The video is usually in an iframe of another site, so
// each frame finds its own and tells the page of the window, where the app reads it.
(function (saved, play) {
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
    // The question at the end of the episode, and what was answered.
    var end = null, choice = null;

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
    // The next episode, opened from the one before: it starts by itself. Not after a reload.
    var start = play && !kept().last, openedAt = Date.now();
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
      skip = end = choice = null;
    }

    window.__aotProgress = {
      read: function () {
        follow();
        return state.d ? { url: location.href, t: state.t, d: state.d, choice: choice } : null;
      },
      end: function (shown, question) {
        follow();
        if (page(shown) !== state.page || choice) return;
        end = question;
        if (player) player.postMessage({ aot: "end", end: end }, "*");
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
      if (m && m.aot === "choice" && end && e.source === player && /^(next|seen|no)$/.test(m.choice)) {
        choice = m.choice;
        end = null;
        return;
      }
      if (m && m.aot === "waiting" && start && e.source && Date.now() - openedAt < 60000) e.source.postMessage({ aot: "play" }, "*");
      if (!m || m.aot !== "video" || !number(m.t) || !number(m.d)) return;
      follow();
      if (e.source) player = e.source;
      // Each time, for a player that was changed or loaded again.
      if (skip && e.source) e.source.postMessage({ aot: "skip", times: skip }, "*");
      if (end && e.source) e.source.postMessage({ aot: "end", end: end }, "*");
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
      start = false;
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
    if (m.aot === "play") begin();
    if (m.aot === "end" && m.end && m.end.labels && number(m.end.from)) ask(m.end);
    if (m.aot !== "resume" || !number(m.t) || !number(m.d)) return;
    resume = m;
  });

  function longest() {
    var best = null, all = document.getElementsByTagName("video");
    for (var i = 0; i < all.length; i++)
      if (isFinite(all[i].duration) && all[i].duration >= MIN_SECONDS && (!best || all[i].duration > best.duration)) best = all[i];
    return best;
  }

  // Asks once a second whether to start, until it plays or the viewer takes over.
  var over = !play, presses = 0;
  if (play) {
    window.addEventListener("pointerdown", function () { over = true; }, true);
    setInterval(function () { if (!over) window.top.postMessage({ aot: "waiting" }, "*"); }, 1000);
  }

  function begin() {
    if (over) return;
    var video = longest();
    if (video && !video.paused) { over = true; return; }
    if (video) {
      var started = video.play();
      if (started && started.catch) started.catch(function () {});
      return;
    }
    // Players that load the video when their button is pressed.
    // Mega has two, one of them hidden, and hides the other as soon as it is pressed.
    var all = document.querySelectorAll(".jw-display-icon-container .jw-icon-display, .vjs-big-play-button, .plyr__control--overlaid, .embedplayer .play-video-button");
    for (var i = 0; i < all.length; i++)
      if (all[i].offsetWidth) {
        if (presses++ < 3) all[i].click();
        return;
      }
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
      question = null;
      closeCard();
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
  var button = null, seen = false, shown = null, shownRest = false, shownAt = 0, movedAt = 0, watching = false;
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
  // knows at which end the difference is. `sure`: the part that is the opening either way, the only
  // one skipped alone. What may be the rest of it, before and after, is offered.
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
      var t = video.currentTime;
      if (t >= from && t < to - 3) return { kind: s.kind, to: to, mixed: s.mixed, sure: Math.abs(off) <= 2 || times.verified !== false };
      if (Math.abs(off) <= 2) continue;
      if (t >= s.start + Math.min(0, off) && t < from) return { kind: s.kind, to: to, mixed: s.mixed };
      var rest = s.end + Math.max(0, off);
      if (rest <= video.duration - 5 && t >= to - 3 && t < rest - 3) return { kind: s.kind, to: rest, mixed: s.mixed, rest: true };
    }
    return null;
  }

  // What the button would do now: go back after a skip nobody asked for, skip, or jump ahead
  // in an episode that nobody has timed.
  function action(video) {
    var s = current(video);
    // Right after an automatic skip, what is left of the opening is of more use than going back.
    if (s && s.rest) return s;
    if (undo && Date.now() - undo.on < 8000) return undo;
    undo = null;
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
    // The question at the end takes its place.
    var s = video.seeking || card ? null : action(video);
    // The credits or the opening over a scene are left to the viewer.
    if (s && times.auto && s.sure && !s.mixed && !skipped[s.kind]) {
      // Going on from the saved minute comes first.
      if (video.paused || resume || Date.now() - askedOn < 2500) return;
      skipped[s.kind] = true;
      undo = { kind: "back", to: video.currentTime, on: Date.now() };
      video.currentTime = s.to;
      s = action(video);
      if (s === undo && !times.labels.back) s = null;
    }
    if (!s) return hide();
    // In sight again for what is left of the same one.
    if (shown !== s.kind || shownRest !== !!s.rest) {
      shown = s.kind;
      shownRest = !!s.rest;
      shownAt = Date.now();
      place(String(times.labels[s.kind] || "") + " (S)");
    } else if (!button.isConnected) raise();
    // Leaves the picture alone after a while, and comes back with the pointer. The jump is a guess:
    // only with the pointer.
    var moved = Date.now() - movedAt < 3000;
    seen = moved || (s.kind !== "jump" && (video.paused || Date.now() - shownAt < 12000));
    set("opacity", seen ? "1" : "0");
    set("pointer-events", seen ? "auto" : "none");
  }

  // The button or its key.
  function press() {
    var s = shown && times && asked && action(asked);
    if (!s) return false;
    undo = null;
    if (s.kind === "jump") skipped.jump = true;
    asked.currentTime = s.to;
    hide();
    return true;
  }

  // What to do at the end: the next one (which marks this one as seen), or leave it as it is. By
  // itself after a countdown when the viewer wants that; a pause stops it.
  var COUNTDOWN = 5000;
  var question = null, answered = "", card = null, ring = null, startedAt = 0, stopped = false, asking = false;

  function ask(q) {
    question = q;
    if (asking) return;
    asking = true;
    setInterval(showEnd, 250);
  }

  function showEnd() {
    var video = asked;
    if (!question || !video || !video.isConnected || sourceOf(video) !== askedFor || answered === askedFor) return closeCard();
    // Gone back to see something again, or credits with a scene after them: the button for those
    // comes first, and the question once they are over. Under 10 seconds is no scene (`auto_next_from`).
    var left = times && current(video);
    if ((video.currentTime < question.from && !video.ended) || (left && left.kind === "ed" && left.to <= video.duration - 10)) {
      stopped = false;
      startedAt = 0;
      return closeCard();
    }
    if (!card) openCard();
    else if (!card.isConnected) raiseCard();
    var counting = number(question.autoFrom) && !stopped && (video.ended || (!video.paused && video.currentTime >= question.autoFrom));
    if (!counting) {
      if (startedAt && video.paused && !video.ended) stopped = true;
      startedAt = 0;
      fillRing(false);
      return;
    }
    if (!startedAt) {
      startedAt = Date.now();
      fillRing(true);
    }
    if (Date.now() - startedAt >= COUNTDOWN) choose(question.next ? "next" : "seen");
  }

  // The outline of the box fills while it counts.
  var filling = null;
  function fillRing(on) {
    if (filling) filling.cancel();
    filling = on && ring && ring.animate
      ? ring.animate([{ strokeDashoffset: 100 }, { strokeDashoffset: 0 }], { duration: COUNTDOWN, fill: "forwards" })
      : null;
  }

  function choose(what) {
    answered = askedFor;
    closeCard();
    // Where it is right now: the app only listens at the end of the episode.
    if (asked) tell(asked);
    window.top.postMessage({ aot: "choice", choice: what }, "*");
    // The next one opens in a moment: this one should not go on sounding behind it.
    if (what === "next" && asked && asked.pause) asked.pause();
  }

  function look(el, how) {
    for (var k in how) el.style.setProperty(k, how[k], "important");
    return el;
  }

  // The picture shows through them; solid under the pointer.
  var GLASS = "rgba(18,18,20,.6)", SOLID = "rgba(18,18,20,.92)";
  function glass(el) {
    el.addEventListener("pointerenter", function () { look(el, { background: SOLID }); });
    el.addEventListener("pointerleave", function () { look(el, { background: GLASS }); });
  }

  function openCard() {
    var l = question.labels, FONT = "600 15px/1.3 system-ui, sans-serif", SVG = "http://www.w3.org/2000/svg";
    hide();
    // Never lower than the control bar of the player, however short the frame is.
    card = look(document.createElement("div"), {
      all: "initial", position: "fixed", inset: "auto 4% max(14%, 76px) auto", margin: "0", "z-index": "2147483647",
      display: "flex", overflow: "visible", "border-radius": "10px", background: GLASS, color: "#fff", font: FONT,
      "text-shadow": "0 1px 3px rgba(0,0,0,.8)"
    });
    glass(card);
    card.setAttribute("role", "group");
    card.setAttribute("aria-label", String(l.title || "").replace("{number}", question.number));
    if (card.showPopover) card.setAttribute("popover", "manual");
    function add(text, what, padding) {
      var b = look(document.createElement("button"), {
        all: "initial", padding: padding, "border-radius": "10px", cursor: "pointer", font: FONT, color: "#fff",
        "text-shadow": "inherit"
      });
      b.type = "button";
      b.textContent = text;
      b.__aotChoice = what;
      card.appendChild(b);
      return b;
    }
    if (question.next) add(l.next, "next", "13px 6px 13px 20px");
    else add(l.seen, "seen", "13px 6px 13px 20px");
    add("\u2715", "no", "13px 16px 13px 12px").setAttribute("aria-label", l.no);
    var svg = look(document.createElementNS(SVG, "svg"), {
      all: "initial", position: "absolute", inset: "1px", width: "calc(100% - 2px)", height: "calc(100% - 2px)",
      overflow: "visible", "pointer-events": "none"
    });
    function outline(color) {
      var r = document.createElementNS(SVG, "rect");
      var at = { width: "100%", height: "100%", rx: "9", pathLength: "100" };
      for (var k in at) r.setAttribute(k, at[k]);
      svg.appendChild(r);
      return look(r, { fill: "none", stroke: color, "stroke-width": "2px" });
    }
    outline("rgba(255,255,255,.3)");
    // Not important: the animation has to win over it.
    ring = outline("#fff");
    ring.style.setProperty("stroke-dasharray", "100");
    ring.style.setProperty("stroke-dashoffset", "100");
    card.appendChild(svg);
    raiseCard();
  }

  function raiseCard() {
    if (card) float(card);
  }

  // Over everything, full screen included. The browser makes all that is outside the full screen
  // element inert: drawn on top of it, but the clicks go through to the player. So it goes inside,
  // unless that element does not draw what it holds (a video, a shadow host).
  function float(el) {
    var full = document.fullscreenElement;
    if (full) put(el, full);
    if (!full || !el.offsetWidth) put(el, document.documentElement);
  }
  function put(el, where) {
    try {
      if (el.showPopover && el.isConnected) el.hidePopover();
      if (el.parentNode !== where) where.appendChild(el);
      if (el.showPopover) el.showPopover();
    } catch (e) {}
  }

  function closeCard() {
    if (card) card.remove();
    fillRing(false);
    startedAt = 0;
    card = ring = null;
  }

  function set(name, value) { button.style.setProperty(name, value, "important"); }

  function place(label) {
    if (!button) {
      button = document.createElement("button");
      button.type = "button";
      // The browser's top layer: over the player, its ads and a video in full screen.
      if (button.showPopover) button.setAttribute("popover", "manual");
      look(button, {
        all: "initial", position: "fixed", inset: "auto 4% max(16%, 88px) auto", margin: "0", "z-index": "2147483647",
        padding: "11px 20px", border: "1px solid rgba(255,255,255,.55)", "border-radius": "8px",
        background: GLASS, color: "#fff", cursor: "pointer", display: "block", "text-shadow": "0 1px 3px rgba(0,0,0,.8)",
        font: "600 15px/1.2 system-ui, sans-serif",
        opacity: "0", transition: "opacity 180ms cubic-bezier(.23,1,.32,1)"
      });
      glass(button);
    }
    // It may have left from under the pointer.
    set("background", GLASS);
    button.textContent = label;
    raise();
  }

  // Again when full screen changes: the last one in the top layer is the one on top.
  function raise() {
    if (button && shown) float(button);
  }
  document.addEventListener("fullscreenchange", raise);
  document.addEventListener("fullscreenchange", raiseCard);

  function hide() {
    shown = null;
    if (button && button.isConnected) button.remove();
  }

  // Whether the pointer is on it. By position too: a video in full screen by itself gets the clicks
  // of what is drawn over it. Not one that has faded away.
  function on(el, e, path, unseen) {
    if (path.indexOf(el) >= 0) return true;
    return !unseen && !!document.fullscreenElement && inside(el.getBoundingClientRect(), e);
  }
  function inside(box, e) {
    var at = e.changedTouches ? e.changedTouches[0] : e;
    return !!at && at.clientX >= box.left && at.clientX <= box.right && at.clientY >= box.top && at.clientY <= box.bottom;
  }

  // Where something was pressed a moment ago. The second click of a double one falls on the player
  // behind, which pauses or leaves full screen, or on the button that came in its place. Decided
  // when the pointer goes down, for all that this click sends, however slow it is.
  var pressed = null, second = false;
  function pressedAt(el) {
    pressed = { box: el.getBoundingClientRect(), on: Date.now() };
    // What is left of this click: the "dblclick", when the one before fell on the player.
    second = true;
  }

  ["pointerdown", "mousedown", "pointerup", "mouseup", "touchstart", "touchend", "click", "dblclick"].forEach(function (type) {
    window.addEventListener(type, function (e) {
      if (type === "pointerdown") {
        second = !!pressed && Date.now() - pressed.on < 500 && inside(pressed.box, e);
        if (second) pressed.on = Date.now();
      }
      // A click without a pointer is the keyboard's, or the page's own.
      var again = second && !(type === "click" && e.detail === 0);
      var path = e.composedPath();
      var onCard = card && on(card, e, path);
      var onButton = !onCard && button && shown && on(button, e, path, !seen);
      if (!onCard && !onButton && !again) return;
      e.stopImmediatePropagation();
      // The focus stays in the player, or its keys stop working. Not for a touch: there would be no click.
      if (type === "mousedown" || type === "click" || type === "dblclick") e.preventDefault();
      if (type !== "click" || again) return;
      if (onCard) {
        for (var i = 0; i < card.children.length; i++) {
          var b = card.children[i];
          if (!b.__aotChoice || !on(b, e, path)) continue;
          pressedAt(card);
          return choose(b.__aotChoice);
        }
      } else if (onButton) {
        pressedAt(button);
        press();
        hide();
      }
    }, true);
  });
})(__SAVED__, __PLAY__);
