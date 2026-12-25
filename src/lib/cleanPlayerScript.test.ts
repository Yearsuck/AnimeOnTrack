// The clean player of the viewer windows, over a page made of a few fake elements.
import { describe, expect, it } from "vitest";
import script from "../../src-tauri/src/clean_player.js?raw";
import rust from "../../src-tauri/src/clean_player.rs?raw";

type Fn = (e?: unknown) => void;

class El {
  parentElement: El | null = null;
  children: El[] = [];
  attrs: Record<string, string> = {};
  classes = new Set<string>();
  look: Record<string, string> = {};
  /** What the site's own style says: "none" hides it. */
  site = "block";
  height = 0;
  writes = 0;
  private text = "";
  constructor(public tagName: string, public id = "") {}
  get textContent() {
    return this.text;
  }
  set textContent(v: string) {
    this.text = v;
    this.writes++;
  }
  classList = {
    add: (...c: string[]) => c.forEach((x) => this.classes.add(x)),
    remove: (...c: string[]) => c.forEach((x) => this.classes.delete(x)),
    contains: (c: string) => this.classes.has(c),
  };
  style = {
    cssText: "",
    setProperty: (k: string, v: string) => void (this.look[k] = v),
    getPropertyValue: (k: string) => this.look[k] ?? "",
    removeProperty: (k: string) => void delete this.look[k],
  };
  setAttribute(k: string, v: string) {
    this.attrs[k] = v;
  }
  getAttribute(k: string) {
    return this.attrs[k] ?? null;
  }
  hasAttribute(k: string) {
    return k in this.attrs;
  }
  removeAttribute(k: string) {
    delete this.attrs[k];
  }
  appendChild(c: El) {
    c.parentElement = this;
    this.children.push(c);
  }
  removeChild(c: El) {
    this.children = this.children.filter((x) => x !== c);
    c.parentElement = null;
  }
  get parentNode() {
    return this.parentElement;
  }
  contains(o: El | null): boolean {
    for (; o; o = o.parentElement) if (o === this) return true;
    return false;
  }
  closest() {
    return null;
  }
  shown(): boolean {
    if ("data-aot-show" in this.attrs) return this.parentElement?.shown() ?? true;
    return this.site !== "none" && (this.parentElement?.shown() ?? true);
  }
  getBoundingClientRect() {
    const on = this.shown();
    const height = on ? this.height : 0;
    return { width: on ? 800 : 0, height, left: 0, top: 0, bottom: height };
  }
  all(): El[] {
    return this.children.flatMap((c) => [c, ...c.all()]);
  }
  matches(sel: string): boolean {
    return sel.split(",").some((s) => {
      if (s.startsWith("#")) return this.id === s.slice(1);
      if (s.startsWith(".")) return this.classes.has(s.slice(1));
      if (s.startsWith("[")) return s.slice(1, -1) in this.attrs;
      const active = /^(\.active>)?(\w+)(\.active)?$/.exec(s);
      if (!active || active[2].toUpperCase() !== this.tagName) return false;
      return (!active[1] || !!this.parentElement?.classes.has("active")) && (!active[3] || this.classes.has("active"));
    });
  }
  querySelectorAll(sel: string): El[] {
    return this.all().filter((e) => e.matches(sel));
  }
  querySelector(sel: string) {
    return this.querySelectorAll(sel)[0] ?? null;
  }
}

function openPage(switcherHeights: number[] = [40], setUp: (page: { media: El; switchers: El[] }) => void = () => {}) {
  const root = new El("HTML");
  const head = new El("HEAD");
  const body = new El("BODY");
  root.appendChild(head);
  root.appendChild(body);
  const h1 = new El("H1");
  h1.textContent = "Show 1";
  const player = new El("DIV", "player");
  player.height = 400;
  const media = new El("IFRAME");
  media.height = 400;
  media.setAttribute("src", "https://v.example/1");
  player.appendChild(media);
  const box = new El("DIV");
  const switchers = switcherHeights.map((h) => {
    const s = new El("UL");
    s.classes.add("servers");
    s.height = h;
    box.appendChild(s);
    return s;
  });
  [h1, player, box].forEach((e) => body.appendChild(e));
  setUp({ media, switchers });

  const listeners: [string, Fn][] = [];
  const target = {
    addEventListener: (t: string, f: Fn) => void listeners.push([t, f]),
    removeEventListener: (t: string, f: Fn) => {
      const i = listeners.findIndex(([a, b]) => a === t && b === f);
      if (i >= 0) listeners.splice(i, 1);
    },
  };
  let changed: () => void = () => {};
  const queued: Fn[] = [];
  class Observer {
    constructor(f: () => void) {
      changed = f;
    }
    observe() {}
    disconnect() {}
  }
  const document = {
    ...target,
    title: "Show",
    readyState: "complete",
    documentElement: root,
    head,
    body,
    fullscreenElement: null,
    activeElement: null,
    hasFocus: () => true,
    createElement: (t: string) => new El(t.toUpperCase()),
    getElementById: (id: string) => root.all().find((e) => e.id === id) ?? null,
    querySelector: (s: string) => root.querySelector(s),
    querySelectorAll: (s: string) => root.querySelectorAll(s),
    elementFromPoint: () => null,
  };
  const window: Record<string, unknown> = { ...target, innerWidth: 800, innerHeight: 600, ResizeObserver: class { observe() {} disconnect() {} } };
  const style = (e: El) => ({ display: e.shown() ? "block" : "none", position: "static", zIndex: "0", backgroundColor: "", opacity: "1" });
  new Function("window", "document", "performance", "getComputedStyle", "MutationObserver", "ResizeObserver", "setTimeout", "clearTimeout", `return (${script})`)(
    window, document, { now: () => 9000 }, style, Observer, window.ResizeObserver, (f: () => void) => queued.push(f), () => {},
  )({ players: ["#player"], switchers: [".servers"] });
  const fire = (type: string, e?: unknown) => listeners.filter(([t]) => t === type).forEach(([, f]) => f(e));
  return {
    root, h1, player, media, box, switchers, listeners, fire,
    change: () => {
      changed();
      queued.splice(0).forEach((f) => f());
    },
    queued,
    bar: () => document.getElementById("aot-bar")!,
    css: () => document.getElementById("aot-style")!.textContent,
    undo: () => (window.__aotClean as { undo: () => void }).undo(),
  };
}

describe("the clean player", () => {
  it("leaves the player exactly what is over the stacked server bars", () => {
    const page = openPage([40, 30, 25]);
    expect(page.switchers.map((s) => s.look.bottom)).toEqual(["0px", "40px", "70px"]);
    expect(page.root.look["--aot-sw"]).toBe("95px");
  });

  it("follows a resize, showing again a server list the narrow layout hides", () => {
    const page = openPage();
    page.box.site = "none";
    page.switchers[0].height = 90;
    page.fire("resize");
    expect(page.box.attrs["data-aot-show"]).toBe("1");
    expect(page.root.look["--aot-sw"]).toBe("90px");
  });

  it("leaves a server list hidden when it was the site that hid it", () => {
    const page = openPage([40, 30]);
    page.switchers[1].site = "none";
    page.change();
    page.fire("resize");
    expect("data-aot-show" in page.switchers[1].attrs).toBe(false);
    expect(page.root.look["--aot-sw"]).toBe("40px");
  });

  it("keeps the frame of a video that starts to play in pieces", () => {
    const page = openPage([40], ({ media }) => {
      media.tagName = "VIDEO";
      media.attrs = {};
    });
    expect(page.media.classes.has("aot-main")).toBe(true);
    page.media.setAttribute("src", "blob:https://site.example/1");
    page.change();
    expect(page.media.classes.has("aot-main")).toBe(true);
  });

  it("frames a video that only shows after a press on the poster", () => {
    const page = openPage([40], ({ media }) => void (media.site = "none"));
    expect(page.media.classes.has("aot-main")).toBe(true);
  });

  it("sizes by width and height, over the site's own !important", () => {
    const css = openPage().css();
    expect(css).toContain(":root .aot-player:not(#aot-x){position:fixed!important");
    expect(css).toContain("height:calc(100% - 34px - var(--aot-sw,0px))!important");
    expect(css).toContain("aspect-ratio:auto!important");
    // A player of another server, hidden by the site, must stay hidden.
    expect(css).not.toMatch(/\.aot-main:not\(\.aot-player\):not\(#aot-x\)\{[^}]*display/);
  });

  it("hands the frame to the player of the server that is on", () => {
    const page = openPage();
    const next = new El("IFRAME");
    next.height = 300;
    next.setAttribute("src", "https://v.example/2");
    page.media.site = "none";
    page.player.appendChild(next);
    page.change();
    expect(next.classes.has("aot-main")).toBe(true);
    expect(page.media.classes.has("aot-main")).toBe(false);
  });

  it("frames a player page as the largest 16:9 box, centred, and lets a video fit itself", () => {
    const css = openPage().css();
    expect(css).toContain(":root iframe.aot-main:not(.aot-player):not(#aot-x){right:0!important;bottom:0!important;margin:auto!important");
    expect(css).toContain("height:min(100%,56.25vw)!important");
    expect(css).toContain(":root .aot-wrap:not(#aot-x){position:static!important");
  });

  it("docks every server bar, skinned or not", () => {
    expect(openPage().css()).toContain(":root .aot-sw:not(#aot-x){position:fixed!important");
  });

  it("restyles a server bar only when its server in use is marked the way it keeps", () => {
    const withServer = (on: boolean) =>
      openPage([40], ({ switchers }) => {
        const server = new El("A");
        if (on) server.classes.add("active");
        switchers[0].appendChild(server);
      }).switchers[0].classes.has("aot-skin");
    expect(withServer(false)).toBe(false);
    expect(withServer(true)).toBe(true);
  });

  it("does not move its marks on a pass where nothing changed", () => {
    const page = openPage();
    let removed = 0;
    const list = page.media.classList;
    const was = list.remove;
    list.remove = (...c: string[]) => ((removed += 1), was(...c));
    page.change();
    expect(removed).toBe(0);
    expect(page.media.classes.has("aot-main")).toBe(true);
  });

  it("says the show and the episode, not the advert around them", () => {
    const page = openPage();
    page.h1.textContent = "Watch Re:Monster Episode 2 Anime English Subbed for Free at Animeland";
    page.change();
    expect(page.bar().textContent).toBe("Re:Monster Episode 2");
  });

  it("keeps the title up to date and writes it only when it changes", () => {
    const page = openPage();
    page.change();
    expect(page.bar().writes).toBe(1);
    page.h1.textContent = "Show 2";
    page.change();
    expect(page.bar().textContent).toBe("Show 2");
  });

  it("puts black behind the see-through bars, whatever the site paints there", () => {
    expect(openPage().css()).toMatch(/\.aot-keep\{[^}]*background:#000!important/);
  });

  it("dims the bars only while a video reports that it plays", () => {
    const page = openPage();
    page.fire("message", { data: { aot: "video", ask: true } });
    expect(page.root.classes.has("aot-playing")).toBe(false);
    page.fire("message", { data: { aot: "video", t: 5 } });
    expect(page.root.classes.has("aot-playing")).toBe(true);
    page.queued.splice(0).forEach((f) => f());
    expect(page.root.classes.has("aot-playing")).toBe(false);
    expect(page.css()).toContain(".aot-playing .aot-sw:hover");
  });

  it("takes everything back, listeners too", () => {
    const page = openPage();
    page.undo();
    expect(page.listeners).toHaveLength(0);
    expect(page.root.look).toEqual({});
    const left = page.root.all().filter((e) => e.classes.size > (e.matches(".servers") ? 1 : 0) || Object.keys(e.attrs).some((a) => a.startsWith("data-aot")) || e.id.startsWith("aot"));
    expect(left).toEqual([]);
  });
});

describe("the veil over a page that opens", () => {
  const guard = rust.replace(/\r/g, "").split('pub const GUARD_SCRIPT: &str = r####"')[1].split('"####;')[0];

  function open(title: string, hostname = "site.example", top = true, protocol = "https:") {
    let now = 1e9;
    let tick = () => {};
    const root = new El("HTML");
    const document = { title, readyState: "complete", documentElement: root, createElement: () => new El("STYLE") };
    const window: Record<string, unknown> = {};
    window.top = top ? window : {};
    class Target {
      addEventListener() {}
      removeEventListener() {}
    }
    new Function("window", "document", "location", "EventTarget", "setInterval", "clearInterval", "Date", guard)(
      window, document, { hostname, protocol }, Target, (f: () => void) => ((tick = f), 1), () => (tick = () => {}), { now: () => now },
    );
    return {
      veiled: () => root.children.length > 0,
      after: (ms: number) => ((now += ms), tick(), root.children.length > 0),
    };
  }

  it("covers a page and leaves by itself", () => {
    const page = open("Show 1");
    expect(page.veiled()).toBe(true);
    expect(page.after(1000)).toBe(true);
    expect(page.after(3000)).toBe(false);
  });

  it("is never over a challenge, AniList or a frame", () => {
    expect(open("Just a moment...").veiled()).toBe(false);
    expect(open("Show", "anilist.co").veiled()).toBe(false);
    expect(open("Show", "site.example", false).veiled()).toBe(false);
  });

  it("waits on the blank page a window starts on for as long as the site takes", () => {
    const page = open("", "", true, "about:");
    expect(page.after(60000)).toBe(true);
  });
});
