<!-- SPDX-License-Identifier: Apache-2.0 -->
<script lang="ts">
  import { forceLink, forceSimulation, forceX, forceY, type Simulation, type SimulationNodeDatum } from "d3-force";
  import { onMount, untrack } from "svelte";
  import {
    cardSpot, dotRadius, drawFrom, drift, easeCamera, EMPTY_TEXT, entry, fitCamera, floats, focusCamera, footprint, frameOf, GROW, grown, hitRadius, labelUp,
    layout, notices, placeLabels, short, spread, wide, zoomCamera, type Camera, type GraphUi, type LayoutDot, type Model, type Side, type Tag,
  } from "./graph";
  import { opens, overlays, wantsTab } from "./nav";
  import { getSide } from "./Side.svelte";
  import type { Area } from "./types";
  import { focusLater } from "./words";

  // The report's areas as dots and its relations as lines. Where a dot sits is only layout.
  let { map, list, drawn, depth, ui = $bindable(), call, still }: {
    map: any;
    list: number;
    drawn: Model;
    depth: number;
    ui: GraphUi;
    call: (command: string, args?: Record<string, unknown>) => void;
    /** Animation is off: everything is where it ends up at once. */
    still: boolean;
  } = $props();

  type Dot = SimulationNodeDatum & { id: string; x: number; y: number };
  type Spot = { x: number; y: number; r: number; p: number };
  const color = (group: string) => {
    const i = drawn.groups.indexOf(group);
    return i < 8 ? i : "x";
  };

  // This project's window state. Taken once: on a switch of project the old view must not write
  // into the new project's.
  const own = untrack(() => ui);
  /** Where each dot belongs, kept for the next time this view is made. Never a place mid-motion. */
  const places = untrack(() => ui.places);
  // Where each dot is drawn now, by area so that filtering does not scramble the picture.
  const kept = new Map<string, Dot>();
  let dots: Dot[] = [];
  let width = $state(0);
  let height = $state(0);
  const ready = $derived(width > 0 && height > 0);
  const radii = $derived(new Map(drawn.nodes.map((n) => [n.id, dotRadius(n.definitions, drawn.nodes.length, width, height)])));

  let canvas: SVGSVGElement;
  let card = $state<HTMLDivElement>();
  const side = getSide();
  let windowWidth = $state(innerWidth);
  /** What the panel covers of the canvas where it lies over the page. */
  const covered = () => (side.shown && overlays(windowWidth) ? 280 : 0);

  // Motion: one loop writes the drawing. None of this is state.
  let view: Camera | null = null;
  /** Where the camera is heading; written to the window state once it has arrived. */
  let aim: Camera | null = null;
  let frame = 0;
  /** The wait until the next floating frame. */
  let idle = 0;
  let last = 0;
  /** Milliseconds the dots have floated: it stands still while the window is away. */
  let clock = 0;
  /** `clock` at the last drawing, and how long each dot has been held still: it floats on from
   *  where it stopped, so it never jumps out from under the pointer. */
  let painted = 0;
  const lag = new Map<string, number>();
  /** When the dots started out from the middle, and the card's numbers from nought; 0 when done. */
  let born = 0;
  let rising = 0;
  let dirty = true;
  /** Something is on its way somewhere; floating alone is not. */
  let moving = false;
  let labels = new Map<string, Side>();
  /** Lets neighbours follow a dragged dot and spring back. */
  let pull: Simulation<Dot, undefined> | null = null;

  const placesOf = () => drawn.nodes.flatMap((n) => places.get(n.id) ?? []);
  /** What the notes take at the top of a narrow canvas (the style sheet moves them there). */
  const notes = () => (width <= 560 && height >= 400 ? 30 : 0);
  /** Fitted below those notes and above the bottom row (folders, notes, zoom). */
  function fitted(points: { x: number; y: number }[]): Camera {
    const to = fitCamera(points, width, height - 30 - notes());
    return { ...to, y: to.y + notes() };
  }
  /** Where the camera belongs; a view the reader has not moved follows the layout. */
  const target = (): Camera => aim ?? own.camera ?? fitted(placesOf());
  /** Dots floating under a reader who does nothing cost CPU for nobody: they rest after this long. */
  const REST = 10_000;
  /** The last input in the window. */
  let touched = performance.now();
  const rested = () => performance.now() - touched >= REST;
  const floating = () => floats(still, document.hidden, document.hasFocus(), rested());
  /** Any input; only resting dots need the loop started again. */
  function stir() {
    const asleep = rested();
    touched = performance.now();
    if (asleep && !still) wake();
  }
  /** The window coming back counts as input. */
  function back() {
    touched = performance.now();
    wake();
  }
  const away = () => dots.some((d) => d !== press?.dot && (d.x !== places.get(d.id)?.x || d.y !== places.get(d.id)?.y));

  function arrive() {
    if (!aim || press) return;
    own.camera = aim;
    aim = null;
  }
  /** Puts every motion at its end. */
  function finish() {
    born = 0;
    if (rising) count(Infinity);
    pull = null;
    for (const d of dots) {
      if (d !== press?.dot) Object.assign(d, places.get(d.id));
    }
    if (!ready) return;
    view = target();
    arrive();
    dirty = true;
    paint();
  }
  /** Drawn on the next frame: an effect can run before the elements it is about are there. */
  function wake() {
    clearTimeout(idle);
    frame ||= requestAnimationFrame(still ? () => ((frame = 0), finish()) : step);
  }
  function changed() {
    dirty = true;
    wake();
  }

  function step(now: number) {
    frame = 0;
    if (!ready) return;
    // Not `now`: a frame asked for after a pause can carry the time of an earlier screen frame.
    const began = performance.now();
    const float = floating();
    const dt = Math.min(0.05, (now - last) / 1000);
    last = now;
    if (float) clock += dt * 1000;
    const part = 1 - Math.exp(-11 * dt);
    if (pull) {
      pull.tick();
      dirty = true;
      if (pull.alpha() < pull.alphaMin()) pull = null;
    } else if (away()) {
      for (const d of dots) {
        const to = places.get(d.id)!;
        if (d === press?.dot) continue;
        d.x = Math.abs(to.x - d.x) < 0.5 ? to.x : d.x + (to.x - d.x) * part;
        d.y = Math.abs(to.y - d.y) < 0.5 ? to.y : d.y + (to.y - d.y) * part;
      }
      dirty = true;
    }
    const to = target();
    const next = view ? easeCamera(view, to, dt) : to;
    if (next.x !== view?.x || next.y !== view.y || next.k !== view.k) dirty = true;
    view = next;
    if (next === to) arrive();
    if (born) {
      dirty = true;
      if (now - born >= 1050) born = 0;
    }
    paint();
    moving = !!(born || rising || pull) || next !== to || away();
    if (moving) frame = requestAnimationFrame(step);
    // Floating alone gets about 30 frames a second. A timer waits between them: asking for every
    // screen frame only to skip it still costs CPU.
    else if (float) idle = window.setTimeout(wake, began + 30 - performance.now());
  }

  /** A line from dot edge to dot edge, so that its arrow is seen. */
  function ends(line: SVGLineElement, from: Spot, to: Spot) {
    const length = Math.hypot(to.x - from.x, to.y - from.y) || 1;
    const ux = (to.x - from.x) / length;
    const uy = (to.y - from.y) / length;
    line.setAttribute("x1", String(from.x + ux * (from.r + 2)));
    line.setAttribute("y1", String(from.y + uy * (from.r + 2)));
    line.setAttribute("x2", String(to.x - ux * (to.r + 2)));
    line.setAttribute("y2", String(to.y - uy * (to.r + 2)));
  }

  /** What a dot's label is placed by. */
  function tagOf(id: string, label: string, spots: Map<string, Spot>): Tag {
    const p = spots.get(id)!;
    const others = drawn.lines.flatMap((l) => (l.a === id ? [spots.get(l.b)] : l.b === id ? [spots.get(l.a)] : []));
    return {
      id, x: p.x, y: p.y, r: p.r, w: wide(label),
      up: labelUp(p.y, others.flatMap((o) => (o ? [o.y] : []))),
      force: id === hot || near.has(id),
    };
  }

  /** Labels keep their size at any zoom: the ones that would overlap wait for a closer look.
   *  What is pointed at never changes their order, so no label moves under the pointer. */
  function place(spots: Map<string, Spot>) {
    const tags = drawn.nodes.filter((n) => spots.has(n.id) && matched.has(n.id))
      .sort((a, b) => b.definitions - a.definitions)
      .map((n) => tagOf(n.id, n.label, spots));
    return placeLabels(tags, [...spots].map(([id, p]) => ({ id, ...p })), { width, height });
  }

  /** Writes the current moment into the drawing. */
  function paint() {
    const cam = view;
    if (!cam || !canvas) return;
    const now = performance.now();
    const spots = new Map<string, Spot>();
    drawn.nodes.forEach((n, i) => {
      const d = kept.get(n.id);
      if (!d) return;
      const p = born ? entry(i, now - born) : 1;
      // Dots start out from the middle.
      const out = 0.08 + 0.92 * p;
      spots.set(n.id, { x: d.x * out * cam.k + cam.x, y: d.y * out * cam.k + cam.y, r: radii.get(n.id)!, p });
    });
    // Labels sit relative to their dot: written again only when something changed.
    const relabel = dirty;
    if (relabel) labels = place(spots);
    dirty = false;

    const order = new Map(drawn.nodes.map((n, i) => [n.id, i]));
    const since = clock - painted;
    painted = clock;
    const shownAt = new Map<string, Spot>();
    for (const node of canvas.querySelectorAll<SVGGElement>(".node")) {
      const id = node.dataset.area!;
      const p = spots.get(id);
      if (!p) continue;
      // A dot the reader is on holds still.
      if (id === hot || id === ui.selected || id === press?.dot?.id) lag.set(id, (lag.get(id) ?? 0) + since);
      const off = still ? { dx: 0, dy: 0 } : drift(order.get(id)! * 1.7, clock - (lag.get(id) ?? 0));
      const at = { ...p, x: p.x + off.dx, y: p.y + off.dy };
      shownAt.set(id, at);
      node.setAttribute("transform", `translate(${at.x} ${at.y})`);
      // While it comes in, a transition would lag behind the values written here.
      node.style.opacity = p.p < 1 ? String(p.p) : "";
      node.style.transition = p.p < 1 ? "none" : "";
      if (!relabel) continue;
      node.querySelector(".hit")!.setAttribute("r", String(hitRadius(p, [...spots.values()])));
      const text = node.querySelector("text")!;
      const where = labels.get(id);
      text.classList.toggle("off", !where);
      if (!where) continue;
      text.setAttribute("x", String(where === "right" ? p.r + 4 : where === "left" ? -p.r - 4 : 0));
      text.setAttribute("y", String(where === "down" ? p.r + 14 : where === "up" ? -p.r - 6 : 4));
      text.style.textAnchor = where === "right" ? "start" : where === "left" ? "end" : "";
      text.dataset.side = where;
      if (id !== hot) continue;
      const to = grown(tagOf(id, drawn.nodes[order.get(id)!].label, spots), where, { width, height });
      text.style.setProperty("--grow-x", `${to.x}px`);
      text.style.setProperty("--grow-y", `${to.y}px`);
      text.style.setProperty("--grow-k", String(to.k));
    }
    for (const line of canvas.querySelectorAll("line")) {
      const from = shownAt.get(line.dataset.a ?? line.dataset.from!);
      const to = shownAt.get(line.dataset.b ?? line.dataset.to!);
      if (!from || !to) continue;
      ends(line, from, to);
      const p = Math.min(from.p, to.p);
      line.style.opacity = p < 1 ? String(p) : "";
      line.style.transition = p < 1 ? "none" : "";
    }
    if (card && picked) placeCard(card, picked.area);
    if (rising) count(now);
  }

  /** Beside where the picked dot will be once the camera is there. */
  function placeCard(box: HTMLDivElement, id: string) {
    const to = target();
    const where = (area: string) => {
      const p = press?.dot?.id === area ? press.dot : places.get(area);
      return p ? { x: p.x * to.k + to.x, y: p.y * to.k + to.y, r: radii.get(area)! } : null;
    };
    const dot = where(id);
    box.classList.toggle("held", !!press);
    // Narrow canvases have no room beside a dot: the style sheet lays the card along the bottom.
    if (width < 480 || !dot) {
      box.style.left = box.style.top = "";
      return;
    }
    // The card clears the dot's label too, at its grown size.
    const label = wide(drawn.nodes.find((n) => n.id === id)!.label) * GROW;
    const at = labels.get(id);
    const centred = Math.max(dot.r * 1.3, label / 2 - 8);
    const reach = {
      left: at === "left" ? dot.r + 4 + label : at === "right" ? dot.r : centred,
      right: at === "right" ? dot.r + 4 + label : at === "left" ? dot.r : centred,
      up: dot.r + 26,
      down: dot.r + 26,
    };
    const others = drawn.lines.flatMap((l) => (l.a === id ? [where(l.b)] : l.b === id ? [where(l.a)] : [])).filter((o) => o !== null);
    // The bottom row (folders, notes, zoom) stays clear.
    const spot = cardSpot({ ...dot, reach }, width, height - 36, box.offsetWidth, box.offsetHeight, covered(), others);
    box.style.left = `${spot.left}px`;
    box.style.top = `${spot.top}px`;
  }

  /** The card's numbers climb. The text node stays the one the template writes to. */
  function count(now: number) {
    const part = Math.min(1, (now - rising) / 420);
    for (const cell of card?.querySelectorAll<HTMLElement>("dd[data-num]") ?? []) {
      cell.firstChild!.nodeValue = String(Math.round(Number(cell.dataset.num) * (1 - (1 - part) ** 3)));
    }
    if (part === 1) rising = 0;
  }

  // Animation switched off or on while the graph is up: a frame already asked for is for the
  // old setting.
  $effect(() => {
    still;
    untrack(() => {
      cancelAnimationFrame(frame);
      frame = 0;
      touched = performance.now();
      changed();
    });
  });

  // A view set on another depth or another set of areas no longer fits.
  $effect(() => {
    const on = frameOf(map, depth);
    untrack(() => {
      if (ui.frame === on) return;
      ui.frame = on;
      ui.camera = ui.before = aim = null;
    });
  });

  /** What the layout depends on: search and candidates leave it as it is. */
  const shape = $derived(JSON.stringify([
    drawn.nodes.map((n) => n.id),
    drawn.lines.filter((l) => !l.candidate).map((l) => [l.a, l.b]),
  ]));
  const windowSize = () => `${innerWidth}x${innerHeight}`;
  const planned = () => drawn.nodes.map((n) => {
    const r = radii.get(n.id)!;
    return { id: n.id, group: n.group, ...places.get(n.id), r, ...footprint(n.label, r) } as LayoutDot;
  });
  const settle = (plan: LayoutDot[]) => {
    for (const d of plan) places.set(d.id, { x: d.x, y: d.y });
  };

  let arranged = false;
  /** Computes where every dot belongs, all at once; getting there is only drawing. */
  function arrange() {
    const first = !arranged;
    arranged = true;
    const known = drawn.nodes.filter((n) => places.has(n.id));
    const all = known.length === drawn.nodes.length;
    // Coming back to the view, dots seen before stay exactly where they were.
    const keep = new Set(first ? known.map((n) => n.id) : []);
    if (!first || !all) {
      const plan = planned();
      // Only proven lines pull: a candidate never changes the layout.
      const springs = drawn.lines.filter((l) => !l.candidate).map((l): [string, string] => [l.a, l.b]);
      layout(plan, springs, drawn.groups.filter((g) => plan.some((d) => d.group === g)), width, height - notes(), all ? 0.3 : 1, keep);
      settle(plan);
      if (!keep.size) ui.sized = windowSize();
    }
    dots = drawn.nodes.map((n) => {
      let d = kept.get(n.id);
      if (!d) kept.set(n.id, (d = { id: n.id, ...places.get(n.id)! }));
      return d;
    });
    pull = null;
    if (first && !known.length && !still && !own.recalled) born = performance.now();
    changed();
  }
  $effect(() => {
    shape;
    if (ready) untrack(arrange);
  });

  // A window of another size gets the same picture in its shape, unless the reader placed the view.
  $effect(() => {
    width;
    height;
    ui.camera;
    untrack(() => {
      if (!ready || !arranged || ui.camera || aim || ui.sized === windowSize()) return;
      const plan = planned();
      spread(plan, width, height - notes());
      settle(plan);
      ui.sized = windowSize();
      changed();
    });
  });

  /** Brings the picked dot closer with its neighbours kept in sight. Measured from the view it
   *  will give back, so that one pick does not zoom the next. */
  function focus(id: string) {
    const home = places.get(id);
    if (!home || !view) return;
    ui.before ??= { camera: ui.camera };
    const linked = drawn.lines.flatMap((l) => (l.a === id ? [places.get(l.b)] : l.b === id ? [places.get(l.a)] : []));
    aim = focusCamera(home, width, height, covered(), (ui.before.camera ?? fitted(placesOf())).k, linked.filter((p) => p !== undefined));
    changed();
  }
  // The panel or a new canvas size takes room: the picked dot comes back into what is left.
  $effect(() => {
    width;
    height;
    covered();
    untrack(() => {
      if (ui.before && ui.selected !== null) focus(ui.selected);
    });
  });

  // A picked dot is brought closer; closing its card gives the view back.
  let gliding = 0;
  let followed = untrack(() => ui.selected);
  $effect(() => {
    const id = ui.selected;
    untrack(() => {
      if (id === followed) return;
      followed = id;
      clearTimeout(gliding);
      if (id === null) {
        if (!ui.before) return;
        aim = null;
        ui.camera = ui.before.camera;
        ui.before = null;
        return;
      }
      if (!still) rising = performance.now();
      // Late enough that the second click of a double-click still finds the dot.
      gliding = window.setTimeout(() => focus(id), still ? 0 : 260);
    });
  });

  // The area's place in the report, which is what the session counts.
  const index = (id: string) => (map.areas as { area: string }[]).findIndex((a) => a.area === id);
  function openArea(id: string) {
    call("select_area", { list, index: index(id) });
    focusLater("#area-title");
  }
  const openTab = (id: string) => call("new_tab_at", { place: { kind: "area", list, index: index(id) } });

  const listen = (node: EventTarget, handlers: Record<string, (e: any) => void>, options?: AddEventListenerOptions) => {
    for (const [type, handler] of Object.entries(handlers)) node.addEventListener(type, handler, options);
    return () => {
      for (const [type, handler] of Object.entries(handlers)) node.removeEventListener(type, handler, options);
    };
  };

  /** The pointer in canvas pixels. */
  const point = (e: MouseEvent) => {
    const box = canvas.getBoundingClientRect();
    return { x: e.clientX - box.left, y: e.clientY - box.top };
  };
  function zoom(factor: number, x = width / 2, y = height / 2) {
    if (!view) return;
    aim = zoomCamera(aim ?? view, x, y, factor);
    changed();
  }
  function fit() {
    aim = ui.camera = ui.before = null;
    changed();
  }
  let unfade = 0;
  /** A search dims and lights at once: no fade for the frame that shows the change. */
  function atOnce() {
    canvas.classList.add("at-once");
    cancelAnimationFrame(unfade);
    unfade = requestAnimationFrame(() => (unfade = requestAnimationFrame(() => canvas.classList.remove("at-once"))));
  }
  /** The camera glides to what the search finds. */
  function search(text: string) {
    atOnce();
    ui.selected = ui.before = null;
    const hits = drawn.nodes.filter((n) => n.id.toLowerCase().includes(text.toLowerCase())).flatMap((n) => places.get(n.id) ?? []);
    if (text && hits.length) aim = fitted(hits);
    else aim = ui.camera = null;
    changed();
  }

  /** The press in progress: on a dot, or on the background when `dot` is null. */
  let press: { dot: Dot | null; x: number; y: number; from: Camera; dragged: boolean; at: number; vx: number; vy: number } | null = null;
  /** Whether the last press moved: the click that follows it is not a pick. */
  let dragged = false;
  const down = (dot: Dot | null) => (e: PointerEvent) => {
    if (e.button !== 0 || !view) return;
    e.stopPropagation();
    ui.filter = false;
    press = { dot, x: e.clientX, y: e.clientY, from: view, dragged: false, at: performance.now(), vx: 0, vy: 0 };
    dragged = false;
    (e.currentTarget as Element).setPointerCapture(e.pointerId);
  };
  /** Each dot held to its place, linked ones at the distance they have there. */
  function spring(heat: number) {
    const home = (d: Dot) => places.get(d.id)!;
    const links = drawn.lines.filter((l) => !l.candidate).map((l) => ({ source: kept.get(l.a)!, target: kept.get(l.b)! }));
    return forceSimulation<Dot>(dots)
      .stop()
      .velocityDecay(0.25)
      .force("x", forceX<Dot>((d) => home(d).x).strength(0.06))
      .force("y", forceY<Dot>((d) => home(d).y).strength(0.06))
      .force("link", forceLink<Dot, (typeof links)[number]>(links).strength(0.25)
        .distance((l) => Math.hypot(home(l.source).x - home(l.target).x, home(l.source).y - home(l.target).y)))
      .alpha(0.3)
      .alphaTarget(heat);
  }
  function drag(e: PointerEvent) {
    if (!press || (!press.dragged && Math.hypot(e.clientX - press.x, e.clientY - press.y) < 4)) return;
    press.dragged = dragged = true;
    const dot = press.dot;
    if (!dot) {
      const next = { ...press.from, x: press.from.x + e.clientX - press.x, y: press.from.y + e.clientY - press.y };
      const now = performance.now();
      const seconds = Math.max(8, now - press.at) / 1000;
      [press.vx, press.vy, press.at] = [(next.x - view!.x) / seconds, (next.y - view!.y) / seconds, now];
      view = aim = next;
      changed();
      return;
    }
    // The view stops following the layout, or it would slide under the pointer.
    ui.camera = view;
    aim = null;
    const to = { x: (point(e).x - view!.x) / view!.k, y: (point(e).y - view!.y) / view!.k };
    if (still) {
      Object.assign(dot, to);
      places.set(dot.id, to);
    } else {
      // Still cooling from the last drag, it warms up again.
      (pull ??= spring(0.3)).alphaTarget(0.3);
      [dot.fx, dot.fy] = [to.x, to.y];
      Object.assign(dot, to);
    }
    changed();
  }
  function release() {
    const held = press;
    press = null;
    if (!held) return;
    const { dot } = held;
    if (dot) {
      dot.fx = dot.fy = null;
      // Where it was dropped is now its place; the others spring back to theirs.
      if (held.dragged) {
        places.set(dot.id, { x: dot.x, y: dot.y });
        if (!still) pull = spring(0);
      }
    } else if (!held.dragged) ui.selected = null;
    // A pan carries on for a moment.
    else if (aim && !still && performance.now() - held.at < 80) aim = { ...aim, x: aim.x + held.vx * 0.14, y: aim.y + held.vy * 0.14 };
    changed();
  }

  const sheet = (node: SVGSVGElement) => {
    canvas = node;
    const off = listen(node, { pointerdown: down(null), pointermove: drag, pointerup: release, pointercancel: release });
    // Not passive: the wheel zooms the graph instead of scrolling the page.
    const wheel = listen(node, {
      wheel: (e: WheelEvent) => {
        e.preventDefault();
        const to = point(e);
        // By how far it turned: a trackpad sends many small steps, and a sideways swipe none.
        if (e.deltaY) zoom(Math.exp(-e.deltaY * 0.0015), to.x, to.y);
      },
    }, { passive: false });
    return () => {
      off();
      wheel();
    };
  };

  let pointed = $state<string | null>(null);
  /** A pointer that left waits this long before letting go: a step to the next dot, or over a
   *  gap, does not flash everything bright. */
  let leaving = 0;
  function pointAt(id: string) {
    clearTimeout(leaving);
    pointed = id;
  }
  /** Only what is still pointed at lets go. */
  function letGo(id: string) {
    if (pointed === id) pointed = null;
  }
  const shown = (id: string | null) => drawn.nodes.some((n) => n.id === id);
  // The dot under the pointer or keyboard, else the picked one. A dot a filter takes away
  // says nothing.
  const hot = $derived(shown(pointed) ? pointed : shown(ui.selected) ? ui.selected : null);
  const near = $derived(new Set(drawn.lines.flatMap((l) => (l.a === hot ? [l.b] : l.b === hot ? [l.a] : []))));
  const matched = $derived(new Set(drawn.nodes.filter((n) => n.match).map((n) => n.id)));
  const faded = (id: string) => (!!hot && id !== hot && !near.has(id)) || !matched.has(id);
  /** Search hits that ring once; a long list of them would only flicker. */
  const rung = $derived(new Set(ui.search ? [...matched].slice(0, 8) : []));

  const said = $derived(notices(map, drawn.unlisted));

  // The card of the picked dot.
  const picked = $derived(shown(ui.selected) ? (map.areas as Area[]).find((a) => a.area === ui.selected) : undefined);
  const incompatible = $derived(map.graph_proof === "incompatible");
  const guesses = $derived(drawn.lines.filter((l) => l.candidate && (l.a === ui.selected || l.b === ui.selected)).length);
  const value = (v: number | null) => (v === null ? "unavailable" : v);
  const dotOf = (id: string) => canvas.querySelector<SVGGElement>(`[data-area="${CSS.escape(id)}"]`);
  const openButton = (id: string) => opens(() => openArea(id), () => openTab(id));
  // Tab goes from the picked dot into its card and on to the next dot; Shift+Tab goes back.
  /** Set only while the card was entered from its dot: reached in page order, Tab leaves it as
   *  usual, or the dots after the picked one and the card would lead into each other forever. */
  let detour = false;
  function cardKeys(e: KeyboardEvent) {
    const dot = dotOf(ui.selected!);
    const from = (e.target as HTMLElement).id;
    let to: Element | null | undefined;
    if (e.key === "Escape" || (e.key === "Tab" && e.shiftKey && from === "graph-open")) to = dot;
    else if (e.key === "Tab" && !e.shiftKey && from === "graph-details" && detour) {
      detour = false;
      to = dot?.nextElementSibling;
    }
    if (!(to instanceof SVGElement)) return;
    e.preventDefault();
    to.focus();
    if (e.key === "Escape") ui.selected = null;
  }

  let filterButton: HTMLButtonElement;
  function filterKeys(e: KeyboardEvent) {
    if (e.key !== "Escape" || !ui.filter) return;
    e.preventDefault();
    ui.filter = false;
    filterButton.focus();
  }

  function area(id: string) {
    return (node: SVGGElement) => {
      const here = opens(
        () => {
          if (!dragged) ui.selected = id;
        },
        () => openTab(id))(node);
      const off = listen(node, {
        pointerdown: (e: PointerEvent) => down(kept.get(id)!)(e),
        dblclick: (e: MouseEvent) => {
          if (!wantsTab(e)) openArea(id);
        },
        keydown: (e: KeyboardEvent) => {
          if (e.key === "Escape") ui.selected = null;
          const open = node.ownerDocument.getElementById("graph-open");
          if (e.key === "Tab" && !e.shiftKey) {
            detour = ui.selected === id && !!open;
            if (detour) {
              e.preventDefault();
              open!.focus();
            }
          }
          if (wantsTab(e) || (e.key !== "Enter" && e.key !== " ")) return;
          e.preventDefault();
          if (e.key === "Enter") openArea(id);
          else ui.selected = id;
        },
        pointerenter: () => pointAt(id),
        pointerleave: () => {
          clearTimeout(leaving);
          leaving = window.setTimeout(() => letGo(id), 110);
        },
        // A mouse click also focuses: only keyboard focus keeps the rest dimmed.
        focus: () => {
          if (node.matches(":focus-visible")) pointAt(id);
        },
        // Also fires while the page takes a focused dot away, where state may not change.
        blur: () => queueMicrotask(() => letGo(id)),
      });
      return () => {
        here();
        off();
      };
    };
  }

  function show(group: string, on: boolean) {
    const hidden = new Set(ui.hidden);
    if (on) hidden.delete(group);
    else hidden.add(group);
    ui.hidden = hidden;
  }
  let depthSelect = $state<HTMLSelectElement>();
  function setDepth(value: string) {
    // The view is taken down while the map loads: the control gets focus back after it.
    ui.refocus = true;
    ui.filter = true;
    call("set_depth", { depth: Number(value) });
  }

  // Anything the drawing shows has changed: written once the elements are there.
  $effect(() => {
    drawn;
    hot;
    ui.selected;
    ui.camera;
    width;
    height;
    covered();
    untrack(changed);
  });
  onMount(() => {
    if (ui.refocus) depthSelect?.focus();
    ui.refocus = false;
    return () => {
      cancelAnimationFrame(frame);
      cancelAnimationFrame(unfade);
      clearTimeout(idle);
      clearTimeout(gliding);
      clearTimeout(leaving);
      // Left mid-glide: the view is where it was heading.
      if (aim) own.camera = aim;
    };
  });
  // A depth whose map is remembered swaps in place: the control never left, so a later
  // visit owes it no focus.
  const level = $derived(depth);
  $effect(() => {
    level;
    ui.refocus = false;
  });
</script>

<!-- A window left alone, or without input for a while, stops floating; a hidden one jumps to the
  end, as it draws no frames. Input is heard on the way down: the canvas stops some of it. -->
<svelte:window bind:innerWidth={windowWidth} onfocus={back} onpointermovecapture={stir} onpointerdowncapture={stir}
  onwheelcapture={stir} onkeydowncapture={stir} />
<svelte:document onvisibilitychange={() => (document.hidden ? finish() : wake())} />

<div class="graph-canvas" bind:clientWidth={width} bind:clientHeight={height}>
  <!-- The controls come first in the page: a keyboard reader does not pass every dot to reach them. -->
  <input id="graph-search" class="float" type="search" placeholder="Search folders" aria-label="Search folders" bind:value={ui.search}
    oninput={(e) => search(e.currentTarget.value)} />
  <button id="graph-filter" class="float" bind:this={filterButton} aria-expanded={ui.filter}
    aria-controls="graph-filter-pop" onclick={() => (ui.filter = !ui.filter)} onkeydown={filterKeys}>Filter</button>
  {#if ui.filter}
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions (keys of the controls inside bubble here) -->
    <div id="graph-filter-pop" class="float" role="group" aria-label="Filter" tabindex="-1" onkeydown={filterKeys}>
      <label>Depth
        <select id="graph-depth" bind:this={depthSelect} value={String(depth)} onchange={(e) => setDepth(e.currentTarget.value)}>
          {#each ["1", "2", "3", "4"] as level}<option value={level}>{level}</option>{/each}
        </select>
      </label>
      <label><input id="graph-calls" type="checkbox" bind:checked={ui.calls} /> CALLS</label>
      <label><input id="graph-references" type="checkbox" bind:checked={ui.references} /> REFERENCES</label>
      <label><input id="graph-candidates" type="checkbox" bind:checked={ui.candidates} /> Show name-match candidates</label>
      <p class="muted">{map.grouping.note}</p>
      <p class="muted">search covers only the folders in this report</p>
    </div>
  {/if}
  <details id="graph-legend" class="float" open={ui.legend} ontoggle={(e) => (ui.legend = e.currentTarget.open)}>
    <summary>Folders</summary>
    <fieldset>
      <legend class="visually-hidden">Folder groups</legend>
      {#each drawn.groups as group (group)}
        <label>
          <input type="checkbox" checked={!ui.hidden.has(group)} onchange={(e) => show(group, e.currentTarget.checked)} />
          <svg class="swatch g{color(group)}" width="10" height="10" aria-hidden="true"><circle cx="5" cy="5" r="5" /></svg>
          <bdi>{group}</bdi>
        </label>
      {/each}
    </fieldset>
  </details>
  <div class="graph-zoom float">
    <button id="graph-zoom-out" aria-label="Zoom out" onclick={() => zoom(1 / 1.3)}>−</button>
    <button id="graph-zoom-in" aria-label="Zoom in" onclick={() => zoom(1.3)}>+</button>
    <button id="graph-fit" onclick={fit}>Fit</button>
  </div>
  <div class="graph-notes">
    {#if drawn.empty}<p id="graph-empty" class="float">{EMPTY_TEXT[drawn.empty]}</p>{/if}
    {#if said.length}
      <details class="graph-notices float">
        <summary class="warn">Report notices: {said.length}</summary>
        {#each said as line}<p class="warn graph-note">{line}</p>{/each}
      </details>
    {/if}
  </div>
  <svg id="graph" role="group" aria-label="Graph of code areas" class:on={!!hot} {@attach sheet}>
    <defs>
      {#each ["graph-arrow", "graph-arrow-lit"] as id}
        <marker {id} viewBox="0 0 8 8" refX="7" refY="4" markerWidth="8" markerHeight="8" markerUnits="userSpaceOnUse" orient="auto-start-reverse">
          <path d="M0 0L8 4L0 8z" />
        </marker>
      {/each}
    </defs>
    <!-- Positions, label places and the card's spot are written by `paint`, never here. -->
    {#if ready}
      {#each drawn.lines as l (`${l.a}\n${l.b}`)}
        {@const lit = l.a === hot || l.b === hot}
        {@const arrow = lit ? "url(#graph-arrow-lit)" : "url(#graph-arrow)"}
        {@const thick = (l.candidate ? 0.75 : Math.min(4, 1 + Math.log2(l.weight) / 2)) + (lit ? 0.75 : 0)}
        {@const from = drawFrom(l, hot)}
        {@const miss = !lit && !matched.has(l.a) && !matched.has(l.b)}
        <line data-a={l.a} data-b={l.b} data-candidate={l.candidate}
          class:candidate={l.candidate} class:lit class:dim={miss || (!!hot && !lit)} class:miss
          stroke-width={thick} marker-start={l.toA ? arrow : undefined} marker-end={l.toB ? arrow : undefined} />
        {#if from}
          <!-- Drawn in from where the relation starts. A new one for each dot pointed at. -->
          {#key from}
            <line class="draw" aria-hidden="true" data-from={from} data-to={from === l.a ? l.b : l.a} pathLength="1" stroke-width={thick} />
          {/key}
        {/if}
      {/each}
      {#each drawn.nodes as n (n.id)}
        {@const r = radii.get(n.id)!}
        <g class="node g{color(n.group)}" class:picked={ui.selected === n.id} class:hot={hot === n.id} class:dim={faded(n.id)}
          class:miss={!matched.has(n.id)} data-area={n.id}
          role="button" tabindex="0" aria-label={n.id} aria-pressed={ui.selected === n.id} {@attach area(n.id)}>
          <title>{n.id}</title>
          <!-- A wider, unseen target: it also covers the gap down to the label. `paint` narrows it
            beside a neighbour. -->
          <circle class="hit" r={r + 9} />
          <circle class="halo" r={r + 7} />
          {#if !still && (ui.selected === n.id || rung.has(n.id))}<circle class="ripple" r={r + 4} />{/if}
          {#if ui.selected === n.id}<circle class="ring" r={r + 4} />{/if}
          <circle class="dot" {r} />
          <text>{short(n.label)}</text>
        </g>
      {/each}
    {/if}
  </svg>
  {#if picked}
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions (keys of the controls inside bubble here) -->
    <div id="graph-card" class="float" class:docked={width < 480} role="group" aria-label="Picked area" tabindex="-1"
      bind:this={card} onkeydown={cardKeys}>
      <h3 class="mono" id="picked-title">{picked.area}</h3>
      <dl>
        <dt>files</dt><dd data-num={picked.files}>{value(picked.files)}</dd>
        <dt>definitions</dt><dd data-num={picked.definitions}>{value(picked.definitions)}</dd>
        {#if !incompatible}
          <dt>proven_in</dt><dd data-num={picked.proven_in}>{value(picked.proven_in)}</dd>
          <dt>proven_out</dt><dd data-num={picked.proven_out}>{value(picked.proven_out)}</dd>
          <dt>unresolved_calls</dt><dd data-num={picked.unresolved_calls}>{value(picked.unresolved_calls)}</dd>
          <dt>Candidate links shown</dt><dd data-num={ui.candidates ? guesses : null}>{ui.candidates ? guesses : "hidden"}</dd>
        {/if}
      </dl>
      {#if incompatible}<p class="muted">Withheld: graph_proof incompatible.</p>{/if}
      <div class="actions">
        <button id="graph-open" class="primary" {@attach openButton(picked.area)}>Open area</button>
        <button id="graph-details" onclick={() => (ui.panel = true)}>Details</button>
      </div>
    </div>
  {/if}
</div>
