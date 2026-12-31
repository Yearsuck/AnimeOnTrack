// The script of the viewer windows that goes back to the server the user watched on.
import { describe, expect, it } from "vitest";
import script from "../../src-tauri/src/server_memory.js?raw";

type Fn = (e: unknown) => void;

function openPage(stored: Record<string, string>, names: string[], hidden: number[] = []) {
  let now = 1e9;
  let tick: (() => void) | null = null;
  const listeners: Record<string, Fn> = {};
  const clicked: number[] = [];
  const buttons = names.map((name, i) => {
    const button = {
      title: "",
      textContent: name,
      className: i === 0 ? "nav-link active" : "nav-link",
      parentElement: null,
      getAttribute: () => null,
      getClientRects: () => (hidden.includes(i) ? [] : [{}]),
      closest: () => button,
      click: () => void clicked.push(i),
    };
    return button;
  });
  const win = { addEventListener: (type: string, f: Fn) => void (listeners[type] = f) } as Record<string, unknown>;
  win.top = win;
  const document = {
    readyState: "complete",
    querySelectorAll: () => buttons,
  };
  const localStorage = {
    getItem: (k: string) => stored[k] ?? null,
    setItem: (k: string, v: string) => void (stored[k] = v),
  };
  new Function("window", "document", "localStorage", "setInterval", "clearInterval", "Date", script.replace("__CONFIG__", '{"buttons":"#s a"}'))(
    win, document, localStorage, (f: () => void) => ((tick = f), 1), () => (tick = null), { now: () => now },
  );
  return {
    stored,
    clicked,
    wait(times = 3) {
      for (let i = 0; i < times; i++) (now += 500), tick?.();
    },
    press: (i: number) => listeners.click({ isTrusted: true, target: buttons[i] }),
    play(reports: number) {
      for (let i = 1; i <= reports; i++) listeners.message({ data: { aot: "video", t: i * 2, d: 1400, ask: false } });
    },
  };
}

describe("the server memory of the viewer windows", () => {
  it("passes over a server that closed, when nothing better is known", () => {
    const fresh = openPage({}, ["StreamSB", "Voe", "Mega"]);
    fresh.wait();
    expect(fresh.clicked).toEqual([1]);
    const missing = openPage({ "aot-server": "yourupload||1" }, ["StreamSB", "Mega"]);
    missing.wait();
    expect(missing.clicked, "the remembered one is not in this episode").toEqual([1]);
    const alive = openPage({}, ["Mega", "StreamSB"]);
    alive.wait();
    expect(alive.clicked, "the choice of the site stays").toEqual([]);
    const only = openPage({}, ["StreamSB"]);
    only.wait();
    expect(only.clicked).toEqual([]);
    const pressed = openPage({}, ["StreamSB", "Mega"]);
    pressed.press(0);
    pressed.wait();
    expect(pressed.clicked, "the user asked for it").toEqual([]);
  });

  it("opens the server that was chosen and watched, wherever it is in the next page", () => {
    const first = openPage({}, ["Mega", "YourUpload"]);
    first.wait();
    first.press(1);
    first.play(30);
    expect(first.clicked).toEqual([]);
    const next = openPage(first.stored, ["Mega", "Voe", " YourUpload "]);
    next.wait();
    expect(next.clicked).toEqual([2]);
  });

  it("does not keep a server that did not play, nor one nobody chose", () => {
    const dead = openPage({}, ["Mega", "Voe"]);
    dead.press(1);
    dead.play(3);
    expect(dead.stored).toEqual({});
    const untouched = openPage({}, ["Mega", "Voe"]);
    untouched.play(30);
    expect(untouched.stored).toEqual({});
  });

  it("leaves the page alone when it is open already, missing, or the user was faster", () => {
    for (const names of [["Voe", "Mega"], ["Mega", "Netu"]]) {
      const page = openPage({ "aot-server": "voe||1" }, names);
      page.wait();
      expect(page.clicked).toEqual([]);
    }
    const faster = openPage({ "aot-server": "voe||1" }, ["Mega", "Voe", "Netu"]);
    faster.press(2);
    faster.wait();
    expect(faster.clicked).toEqual([]);
  });

  it("tells two servers of the same name apart, and presses none that is hidden", () => {
    const first = openPage({}, ["Mega", "Voe", "Mega"]);
    first.press(2);
    first.play(30);
    const next = openPage(first.stored, ["Mega", "Mega", "Voe"]);
    next.wait();
    expect(next.clicked).toEqual([1]);
    const fewer = openPage(first.stored, ["Voe", "Mega"]);
    fewer.wait();
    expect(fewer.clicked).toEqual([1]);
    const hidden = openPage(first.stored, ["Voe", "Mega"], [1]);
    hidden.wait();
    expect(hidden.clicked).toEqual([]);
  });

  it("does not keep a name that is only a number", () => {
    const page = openPage({}, ["OPCIÓN 1", "OPCIÓN 2"]);
    page.press(1);
    page.play(30);
    expect(page.stored).toEqual({});
  });
});
