// Runs in the page of a viewer window, before the page's own scripts. The sites always open the
// same server first, also when its video is gone: this one goes back to the server the user chose
// and really watched on, or else passes over one that closed. Kept in the site's own storage, so each site has its own.
(function (cfg) {
  if (window !== window.top || window.__aotServer) return;
  window.__aotServer = true;
  var NAME = "aot-server";
  // Reports of a playing video, one every 2 s, before a choice counts.
  var ENOUGH = 10;
  // Services that closed and that old episodes still offer, often as the first one: a black page.
  var CLOSED = /^streamsb\|/;
  var chosen = null, reports = 0, touched = false, tries = 0, readyAt = 0;

  function text(s) { return String(s || "").replace(/\s+/g, " ").trim().toLowerCase().slice(0, 40); }

  // "Option 2" is another server in every episode: only a real name is worth keeping.
  function nameOf(button) {
    var tip = button.parentElement && button.parentElement.querySelector(".tooltip-text");
    var names = [button.getAttribute("data-original-title"), button.title, tip && tip.textContent, button.textContent];
    for (var i = 0; i < names.length; i++) {
      var name = text(names[i]);
      if (name && !/^(opci[oó]n|option|server|servidor)?\s*\d*$/.test(name)) return name;
    }
    return "";
  }

  // The servers on show: the ones of another language are in the page too, hidden. Two can have the
  // same name, so the key says which of them, and the language where the site tells it (JKAnime).
  function servers() {
    var all = [], seen = {}, found = document.querySelectorAll(cfg.buttons);
    for (var i = 0; i < found.length; i++) {
      var name = nameOf(found[i]);
      if (!name || !found[i].getClientRects().length) continue;
      name += "|" + (/(^|\s)(lg_\d+)(\s|$)/.exec(found[i].className) || ["", "", ""])[2];
      seen[name] = (seen[name] || 0) + 1;
      all.push({ button: found[i], name: name, key: name + "|" + seen[name] });
    }
    return all;
  }

  function active(button) {
    var on = /(^|\s)(active|selected|current)(\s|$)/;
    return on.test(button.className) || on.test((button.parentElement || button).className);
  }

  function pick() {
    var want = "";
    try { want = localStorage.getItem(NAME) || ""; } catch (e) {}
    if (touched) return true;
    var all = servers();
    if (!all.length) return false;
    // The page's own handlers have to be there; some ad keeps "load" from ever coming.
    if (!readyAt) readyAt = Date.now();
    if (document.readyState !== "complete" && Date.now() - readyAt < 4000) return false;
    var of = function (s) { return s.name === want.replace(/\|\d+$/, ""); };
    var it = want && (all.filter(function (s) { return s.key === want; })[0] || all.filter(of)[0]);
    var open = all.filter(function (s) { return active(s.button); })[0] || all[0];
    if (!it && CLOSED.test(open.name)) it = all.filter(function (s) { return !CLOSED.test(s.name); })[0];
    if (it && open !== it) it.button.click();
    return true;
  }

  var timer = setInterval(function () {
    if (pick() || ++tries > 120) clearInterval(timer);
  }, 500);

  window.addEventListener("click", function (e) {
    if (!e.isTrusted || !e.target || !e.target.closest) return;
    var button = e.target.closest(cfg.buttons);
    if (!button) return;
    touched = true;
    reports = 0;
    var it = servers().filter(function (s) { return s.button === button; })[0];
    chosen = it ? it.key : null;
  }, true);

  // From watch_progress.js: a long video that is playing.
  window.addEventListener("message", function (e) {
    var m = e.data;
    if (!m || m.aot !== "video" || m.ask || !(m.t > 0) || !chosen || ++reports !== ENOUGH) return;
    try { localStorage.setItem(NAME, chosen); } catch (x) {}
  });
})(__CONFIG__);
