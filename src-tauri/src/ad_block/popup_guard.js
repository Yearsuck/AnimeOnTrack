// Runs in every frame of the viewer windows, before the page's own scripts. The windows refuse
// pop-ups, so `window.open` answered null: the ad script took that as "not opened yet", kept its
// click trap in front of the player and every press of play was lost. Here it gets a window that
// looks open, and lets go.
(function () {
  if (window.__aotPopups) return;
  window.__aotPopups = true;
  // Challenge pages look for changed built-ins and would refuse the visitor.
  if (/(^|\.)(challenges\.cloudflare\.com|hcaptcha\.com|recaptcha\.net|google\.com)$/.test(location.hostname)) return;

  // Ads that are part of the player's own page: with their ad refused the boxes stay as an empty
  // card over the video. YourUpload adds buttons to its player that sell a VPN and other sites.
  var boxes = [
    [/(^|\.)mp4upload\.com$/, "#m4ov,#overlayads,#lay"],
    [/(^|\.)yourupload\.com$/, ".gigenet-button,.animegg-button,.burstcloud-button,.kado-button,.roms-get-button"]
  ];
  for (var i = 0; i < boxes.length; i++) if (boxes[i][0].test(location.hostname)) hide(boxes[i][1]);
  function hide(selector) {
    var style = document.createElement("style");
    style.textContent = selector + "{display:none!important}";
    if (document.documentElement) document.documentElement.appendChild(style);
    else document.addEventListener("readystatechange", function add() {
      document.removeEventListener("readystatechange", add);
      document.documentElement.appendChild(style);
    });
  }

  function nothing() {}
  function decoy() {
    var doc = { open: nothing, close: nothing, write: nothing, writeln: nothing, body: null, readyState: "complete" };
    var win = {
      closed: false, opener: null, name: "", length: 0, innerWidth: 1024, innerHeight: 768,
      outerWidth: 1024, outerHeight: 768, screenX: 0, screenY: 0, document: doc,
      location: { href: "about:blank", assign: nothing, replace: nothing, reload: nothing },
      focus: nothing, blur: nothing, postMessage: nothing, moveTo: nothing, moveBy: nothing,
      resizeTo: nothing, resizeBy: nothing, addEventListener: nothing, removeEventListener: nothing,
      close: function () { win.closed = true; }
    };
    win.window = win.self = win.top = win.parent = win;
    return win;
  }

  var open = window.open;
  window.open = function (url, target) {
    // These names stay in this window: it is how some server pickers change the video.
    if (/^_(self|parent|top)$/i.test(String(target || ""))) return open.apply(window, arguments);
    // Neither does the name of a frame of this page.
    for (var i = 0, frames = document.getElementsByTagName("iframe"); target && i < frames.length; i++)
      if (frames[i].name === String(target)) return open.apply(window, arguments);
    return decoy();
  };

  // The other way to open one: a link made on the spot, never put in the page, and clicked.
  var click = HTMLElement.prototype.click;
  HTMLElement.prototype.click = function () {
    if (this instanceof HTMLAnchorElement && !this.isConnected && !this.hasAttribute("download") &&
        /^_blank$/i.test(this.target)) return;
    return click.apply(this, arguments);
  };

  // A Cloudflare check served by the site itself: it gets the browser's own functions back.
  document.addEventListener("readystatechange", function () {
    if (!window._cf_chl_opt) return;
    window.open = open;
    HTMLElement.prototype.click = click;
  });
})();
