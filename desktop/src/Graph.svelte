<!-- SPDX-License-Identifier: Apache-2.0 -->
<script lang="ts">
  import { forceLink, forceManyBody, forceSimulation, forceX, forceY, type Simulation, type SimulationNodeDatum } from "d3-force";
  import { onMount, untrack } from "svelte";
  import { clearLines, EMPTY_TEXT, fit, notices, separate, zoomAt, type GraphUi, type Model, type ViewBox } from "./graph";
  import { opens, wantsTab } from "./nav";
  import { focusLater } from "./words";

  // The report's areas as dots and its relations as lines. Where a dot sits is only layout.
  let { map, list, drawn, depth, ui = $bindable(), call }: {
    map: any;
    list: number;
    drawn: Model;
    depth: number;
    ui: GraphUi;
    call: (command: string, args?: Record<string, unknown>) => void;
  } = $props();

  type Dot = SimulationNodeDatum & { id: string; group: string; x: number; y: number; r: number; hw: number; hh: number };
  /** Asked of the system once a view: no motion means the layout is computed, then shown. */
  const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
  const radius = (definitions: number) => Math.min(14, 5 + Math.sqrt(definitions) / 3);
  const short = (label: string) => (label.length > 28 ? `${label.slice(0, 27)}…` : label);
  const color = (group: string) => {
    const i = drawn.groups.indexOf(group);
    return i < 8 ? i : "x";
  };

  // Plain objects for d3, kept by area so that filtering does not scramble the layout.
  const kept = new Map<string, Dot>();
  let dots: Dot[] = [];
  let simulation: Simulation<Dot, undefined> | undefined;
  let at = $state.raw<Record<string, { x: number; y: number; r: number }>>({});
  let width = $state(0);
  let height = $state(0);
  let box = $state.raw<ViewBox>(fit([], 0, 0));
  /** The reader moved the view: it no longer follows the layout. */
  let moved = false;

  function refit() {
    moved = false;
    // A dot with its label under it.
    box = fit(dots.flatMap((d) => [{ x: d.x - d.hw, y: d.y - d.r }, { x: d.x + d.hw, y: d.y + d.r + 16 }]), width, height);
  }
  function render() {
    at = Object.fromEntries(dots.map((d) => [d.id, { x: d.x, y: d.y, r: d.r }]));
    if (!moved) refit();
  }

  /** What the layout depends on: search and candidates leave it as it is. */
  const shape = $derived(JSON.stringify([
    drawn.nodes.map((n) => n.id),
    drawn.lines.filter((l) => !l.candidate).map((l) => [l.a, l.b]),
  ]));

  function arrange() {
    const settled = drawn.nodes.length > 0 && drawn.nodes.every((n) => kept.has(n.id));
    dots = drawn.nodes.map((n) => {
      let d = kept.get(n.id);
      if (!d) {
        // d3 places a dot without a position on a spiral, the same one every time.
        d = { id: n.id, group: n.group } as Dot;
        kept.set(n.id, d);
      }
      d.r = radius(n.definitions);
      d.hw = Math.max(d.r, short(n.label).length * 3.4) + 5;
      d.hh = d.r + 11;
      return d;
    });
    // Folder groups gather around a place of their own, on a ring.
    const groups = drawn.groups.filter((g) => dots.some((d) => d.group === g));
    const wide = Math.max(0.6, Math.min(2, (width || 800) / (height || 600)));
    const ring = groups.length > 1 ? 12 * Math.sqrt(dots.length) : 0;
    const anchor = new Map(groups.map((g, i) => {
      const angle = (2 * Math.PI * i) / groups.length;
      return [g, { x: ring * Math.cos(angle), y: ring * Math.sin(angle) }];
    }));
    // Only proven lines pull: a candidate never changes the layout.
    const proven = drawn.lines.filter((l) => !l.candidate);
    const springs = proven.map((l) => ({ source: l.a, target: l.b }));
    const segments = proven.map((l): [Dot, Dot] => [kept.get(l.a)!, kept.get(l.b)!]);
    const sim = forceSimulation<Dot>(dots)
      .force("charge", forceManyBody<Dot>().strength(-40).distanceMax(260))
      .force("link", forceLink<Dot, { source: string | Dot; target: string | Dot }>(springs).id((d) => d.id).distance(100).strength(0.25))
      // A label is far wider than it is high: pulling harder sideways gives a layout shaped like the canvas.
      .force("x", forceX<Dot>((d) => anchor.get(d.group)!.x).strength(0.3 / wide))
      .force("y", forceY<Dot>((d) => anchor.get(d.group)!.y).strength(0.022 * wide))
      .force("box", () => {
        clearLines(dots, segments);
        separate(dots);
        separate(dots);
      })
      .stop();
    simulation = sim;
    if (still) sim.tick(300);
    else if (settled) sim.alpha(0.3);
    else sim.tick(90);
    render();
    if (!still) sim.on("tick", render).restart();
    return () => {
      sim.stop();
    };
  }
  $effect(() => {
    shape;
    return untrack(arrange);
  });
  // A canvas that changed size is filled again, unless the reader has moved the view.
  $effect(() => {
    width;
    height;
    untrack(() => {
      if (!moved) refit();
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

  let canvas: SVGSVGElement;
  const point = (e: MouseEvent) => new DOMPoint(e.clientX, e.clientY).matrixTransform(canvas.getScreenCTM()!.inverse());
  function zoom(factor: number, x = box.x + box.w / 2, y = box.y + box.h / 2) {
    moved = true;
    box = zoomAt(box, x, y, factor);
  }

  /** The press in progress: on a dot, or on the background when `dot` is null. */
  let press: { dot: Dot | null; x: number; y: number; from: DOMPoint; dragged: boolean } | null = null;
  /** Whether the last press moved: the click that follows it is not a pick. */
  let dragged = false;
  const down = (dot: Dot | null) => (e: PointerEvent) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    press = { dot, x: e.clientX, y: e.clientY, from: point(e), dragged: false };
    dragged = false;
    (e.currentTarget as Element).setPointerCapture(e.pointerId);
  };
  function drag(e: PointerEvent) {
    if (!press || (!press.dragged && Math.hypot(e.clientX - press.x, e.clientY - press.y) < 4)) return;
    press.dragged = dragged = true;
    moved = true;
    const to = point(e);
    const dot = press.dot;
    if (!dot) box = { ...box, x: box.x - (to.x - press.from.x), y: box.y - (to.y - press.from.y) };
    else if (still) {
      dot.x = to.x;
      dot.y = to.y;
      render();
    } else {
      dot.fx = to.x;
      dot.fy = to.y;
      simulation?.alphaTarget(0.3).restart();
    }
  }
  function release() {
    if (press?.dot) {
      press.dot.fx = press.dot.fy = null;
      simulation?.alphaTarget(0);
    } else if (press && !press.dragged) ui.selected = null;
    press = null;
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
        zoom(Math.exp(-e.deltaY * 0.0015), to.x, to.y);
      },
    }, { passive: false });
    return () => {
      off();
      wheel();
    };
  };

  let pointed = $state<string | null>(null);
  // A dot a filter takes away says nothing when the pointer leaves it.
  const hot = $derived(drawn.nodes.some((n) => n.id === pointed) ? pointed : null);
  const near = $derived(new Set(drawn.lines.flatMap((l) => (l.a === hot ? [l.b] : l.b === hot ? [l.a] : []))));
  const matched = $derived(new Set(drawn.nodes.filter((n) => n.match).map((n) => n.id)));
  const faded = (id: string) => (hot ? id !== hot && !near.has(id) : !matched.has(id));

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
          if (wantsTab(e) || (e.key !== "Enter" && e.key !== " ")) return;
          e.preventDefault();
          if (e.key === "Enter") openArea(id);
          else ui.selected = id;
        },
        pointerenter: () => (pointed = id),
        pointerleave: () => (pointed = null),
        // A mouse click also focuses: only keyboard focus keeps the rest dimmed.
        focus: () => {
          if (node.matches(":focus-visible")) pointed = id;
        },
        // Also fires while the page takes a focused dot away, where state may not change.
        blur: () => queueMicrotask(() => (pointed = null)),
      });
      return () => {
        here();
        off();
      };
    };
  }

  /** A line from dot edge to dot edge, so that its arrow is seen. */
  function ends(a: string, b: string) {
    const from = at[a];
    const to = at[b];
    if (!from || !to) return null;
    const length = Math.hypot(to.x - from.x, to.y - from.y) || 1;
    const ux = (to.x - from.x) / length;
    const uy = (to.y - from.y) / length;
    return {
      x1: from.x + ux * (from.r + 2), y1: from.y + uy * (from.r + 2),
      x2: to.x - ux * (to.r + 2), y2: to.y - uy * (to.r + 2),
    };
  }

  function show(group: string, on: boolean) {
    const hidden = new Set(ui.hidden);
    if (on) hidden.delete(group);
    else hidden.add(group);
    ui.hidden = hidden;
  }
  let depthSelect: HTMLSelectElement;
  function setDepth(value: string) {
    // The view is taken down while the map loads: the control gets focus back after it.
    ui.refocus = true;
    call("set_depth", { depth: Number(value) });
  }
  onMount(() => {
    if (ui.refocus) depthSelect.focus();
    ui.refocus = false;
  });
</script>

<details class="graph-filters" open={ui.open} ontoggle={(e) => (ui.open = e.currentTarget.open)}>
  <summary>Filters <span class="muted">· search covers only the folders in this report</span></summary>
  <div class="fields">
    <label>Search folders <input id="graph-search" type="search" bind:value={ui.search} /></label>
    <label>Depth
      <select id="graph-depth" bind:this={depthSelect} value={String(depth)} onchange={(e) => setDepth(e.currentTarget.value)}>
        {#each ["1", "2", "3", "4"] as level}<option value={level}>{level}</option>{/each}
      </select>
    </label>
    <label><input id="graph-calls" type="checkbox" bind:checked={ui.calls} /> CALLS</label>
    <label><input id="graph-references" type="checkbox" bind:checked={ui.references} /> REFERENCES</label>
    <label><input id="graph-candidates" type="checkbox" bind:checked={ui.candidates} /> Show name-match candidates</label>
  </div>
  <fieldset class="graph-groups">
    <legend>Folder groups</legend>
    <div>
      {#each drawn.groups as group (group)}
        <label>
          <input type="checkbox" checked={!ui.hidden.has(group)} onchange={(e) => show(group, e.currentTarget.checked)} />
          <svg class="swatch g{color(group)}" width="10" height="10" aria-hidden="true"><circle cx="5" cy="5" r="5" /></svg>
          <bdi>{group}</bdi>
        </label>
      {/each}
    </div>
  </fieldset>
</details>

<div class="graph-notes">
  {#if drawn.empty}<p id="graph-empty">{EMPTY_TEXT[drawn.empty]}</p>{/if}
  {#each notices(map, drawn.unlisted) as line}<p class="warn graph-note">{line}</p>{/each}
</div>

<div class="graph-canvas" bind:clientWidth={width} bind:clientHeight={height}>
  <div class="graph-zoom">
    <button id="graph-zoom-out" onclick={() => zoom(1 / 1.3)}>Zoom −</button>
    <button id="graph-zoom-in" onclick={() => zoom(1.3)}>Zoom +</button>
    <button id="graph-fit" onclick={refit}>Fit</button>
  </div>
  <svg id="graph" viewBox="{box.x} {box.y} {box.w} {box.h}" role="group" aria-label="Graph of code areas" {@attach sheet}>
    <defs>
      <marker id="graph-arrow" viewBox="0 0 8 8" refX="7" refY="4" markerWidth="8" markerHeight="8" markerUnits="userSpaceOnUse" orient="auto-start-reverse">
        <path d="M0 0L8 4L0 8z" />
      </marker>
    </defs>
    {#each drawn.lines as l (`${l.a}\n${l.b}`)}
      {@const e = ends(l.a, l.b)}
      {#if e}
        <line x1={e.x1} y1={e.y1} x2={e.x2} y2={e.y2} data-a={l.a} data-b={l.b} data-candidate={l.candidate}
          class:candidate={l.candidate} class:dim={hot ? l.a !== hot && l.b !== hot : !matched.has(l.a) && !matched.has(l.b)}
          stroke-width={l.candidate ? 0.75 : Math.min(4, 1 + Math.log2(l.weight) / 2)}
          marker-start={l.toA ? "url(#graph-arrow)" : undefined} marker-end={l.toB ? "url(#graph-arrow)" : undefined} />
      {/if}
    {/each}
    {#each drawn.nodes as n (n.id)}
      {@const p = at[n.id]}
      {#if p}
        <g class="node g{color(n.group)}" class:picked={ui.selected === n.id} class:dim={faded(n.id)} data-area={n.id}
          transform="translate({p.x} {p.y})" role="button" tabindex="0" aria-label={n.id} aria-pressed={ui.selected === n.id}
          {@attach area(n.id)}>
          <title>{n.id}</title>
          {#if ui.selected === n.id}<circle class="ring" r={p.r + 4} />{/if}
          <circle class="dot" r={p.r} />
          <text y={p.r + 13}>{short(n.label)}</text>
        </g>
      {/if}
    {/each}
  </svg>
</div>
