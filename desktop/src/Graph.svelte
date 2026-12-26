<!-- SPDX-License-Identifier: Apache-2.0 -->
<script lang="ts">
  import { forceLink, forceManyBody, forceSimulation, forceX, forceY, type Simulation, type SimulationNodeDatum } from "d3-force";
  import { onMount, untrack } from "svelte";
  import {
    cardSpot, clearLines, EMPTY_TEXT, fitCamera, frameOf, labelUp, notices, placeLabels, separate, zoomCamera,
    type Camera, type GraphUi, type Model,
  } from "./graph";
  import { opens, overlays, wantsTab } from "./nav";
  import { getSide } from "./Side.svelte";
  import type { Area } from "./types";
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
  /** The pixels a label takes: 12px system text, and its halo. */
  const wide = (label: string) => short(label).length * 6.6 + 6;
  const color = (group: string) => {
    const i = drawn.groups.indexOf(group);
    return i < 8 ? i : "x";
  };

  // Plain objects for d3, kept by area so that filtering does not scramble the layout.
  const kept = new Map<string, Dot>();
  // Where the dots were left, for the next time this view is made. Taken once: on a switch of
  // project the old view must not write into the new project's window state.
  const places = untrack(() => ui.places);
  let dots: Dot[] = [];
  let simulation: Simulation<Dot, undefined> | undefined;
  /** World positions; `r` is the radius on screen. */
  let at = $state.raw<Record<string, { x: number; y: number; r: number }>>({});
  let width = $state(0);
  let height = $state(0);
  // Until the reader moves the view it follows the layout.
  // Fitted above the bottom row (folders, notes, zoom).
  const cam = $derived(ui.camera ?? fitCamera(Object.values(at), width, height - 30));
  /** The dots in canvas pixels; none before the canvas has a size. */
  const onScreen = $derived<typeof at>(width && height
    ? Object.fromEntries(Object.entries(at).map(([id, p]) => [id, { x: p.x * cam.k + cam.x, y: p.y * cam.k + cam.y, r: p.r }]))
    : {});

  // A view set on another depth or another set of areas no longer fits.
  $effect(() => {
    const frame = frameOf(map, depth);
    untrack(() => {
      if (ui.frame === frame) return;
      ui.frame = frame;
      ui.camera = null;
    });
  });

  function render() {
    at = Object.fromEntries(dots.map((d) => [d.id, { x: d.x, y: d.y, r: d.r }]));
    for (const d of dots) places.set(d.id, { x: d.x, y: d.y });
  }

  /** What the layout depends on: search and candidates leave it as it is. */
  const shape = $derived(JSON.stringify([
    drawn.nodes.map((n) => n.id),
    drawn.lines.filter((l) => !l.candidate).map((l) => [l.a, l.b]),
  ]));

  let arranged = false;
  function arrange() {
    const first = !arranged;
    arranged = true;
    const settled = drawn.nodes.length > 0 && drawn.nodes.every((n) => places.has(n.id));
    dots = drawn.nodes.map((n) => {
      let d = kept.get(n.id);
      if (!d) {
        // d3 places a dot without a position on a spiral, the same one every time.
        d = { id: n.id, group: n.group, ...places.get(n.id) } as Dot;
        kept.set(n.id, d);
      }
      d.r = radius(n.definitions);
      d.hw = Math.max(d.r, wide(n.label) / 2) + 4;
      d.hh = d.r + 11;
      return d;
    });
    // Folder groups gather around a place of their own, on a ring.
    const groups = drawn.groups.filter((g) => dots.some((d) => d.group === g));
    const shape = Math.max(0.6, Math.min(2, (width || 800) / (height || 600)));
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
      .force("x", forceX<Dot>((d) => anchor.get(d.group)!.x).strength(0.3 / shape))
      .force("y", forceY<Dot>((d) => anchor.get(d.group)!.y).strength(0.022 * shape))
      .force("box", () => {
        clearLines(dots, segments);
        separate(dots);
        separate(dots);
      })
      .stop();
    simulation = sim;
    const known = dots.filter((d) => places.has(d.id));
    if (first && known.length) {
      // Dots seen before stay exactly where they were; only new ones find a place.
      for (const d of known) [d.fx, d.fy] = [d.x, d.y];
      if (known.length < dots.length) sim.tick(300);
      for (const d of known) d.fx = d.fy = null;
      sim.alpha(0);
    } else if (still) sim.tick(300);
    else if (settled) sim.alpha(0.3);
    else sim.tick(90);
    render();
    if (!still) {
      sim.on("tick", render);
      // Even a cold simulation nudges the dots once it runs: started only with heat left.
      if (sim.alpha() > sim.alphaMin()) sim.restart();
    }
    return () => {
      sim.stop();
    };
  }
  $effect(() => {
    shape;
    return untrack(arrange);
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
  /** The pointer in canvas pixels. */
  const point = (e: MouseEvent) => {
    const box = canvas.getBoundingClientRect();
    return { x: e.clientX - box.left, y: e.clientY - box.top };
  };
  const zoom = (factor: number, x = width / 2, y = height / 2) => (ui.camera = zoomCamera(cam, x, y, factor));

  /** The press in progress: on a dot, or on the background when `dot` is null. */
  let press: { dot: Dot | null; x: number; y: number; from: Camera; dragged: boolean } | null = null;
  /** Whether the last press moved: the click that follows it is not a pick. */
  let dragged = false;
  const down = (dot: Dot | null) => (e: PointerEvent) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    ui.filter = false;
    press = { dot, x: e.clientX, y: e.clientY, from: cam, dragged: false };
    dragged = false;
    (e.currentTarget as Element).setPointerCapture(e.pointerId);
  };
  function drag(e: PointerEvent) {
    if (!press || (!press.dragged && Math.hypot(e.clientX - press.x, e.clientY - press.y) < 4)) return;
    press.dragged = dragged = true;
    const dot = press.dot;
    if (!dot) {
      ui.camera = { ...press.from, x: press.from.x + e.clientX - press.x, y: press.from.y + e.clientY - press.y };
      return;
    }
    // The view stops following the layout, or it would slide under the pointer.
    ui.camera ??= press.from;
    const to = { x: (point(e).x - cam.x) / cam.k, y: (point(e).y - cam.y) / cam.k };
    if (still) {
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
        if (e.deltaY) zoom(Math.exp(-e.deltaY * 0.0015), to.x, to.y);
      },
    }, { passive: false });
    return () => {
      off();
      wheel();
    };
  };

  let pointed = $state<string | null>(null);
  const shown = (id: string | null) => drawn.nodes.some((n) => n.id === id);
  // The dot under the pointer or keyboard, else the picked one. A dot a filter takes away
  // says nothing.
  const hot = $derived(shown(pointed) ? pointed : shown(ui.selected) ? ui.selected : null);
  const near = $derived(new Set(drawn.lines.flatMap((l) => (l.a === hot ? [l.b] : l.b === hot ? [l.a] : []))));
  const matched = $derived(new Set(drawn.nodes.filter((n) => n.match).map((n) => n.id)));
  const faded = (id: string) => (!!hot && id !== hot && !near.has(id)) || !matched.has(id);

  // Labels keep their size at any zoom: the ones that would overlap wait for a closer look.
  const labels = $derived.by(() => {
    const tags = drawn.nodes.filter((n) => onScreen[n.id] && !faded(n.id)).map((n) => {
      const p = onScreen[n.id];
      const others = drawn.lines.flatMap((l) => (l.a === n.id ? [onScreen[l.b]] : l.b === n.id ? [onScreen[l.a]] : []));
      return {
        id: n.id, x: p.x, y: p.y, r: p.r, w: wide(n.label), definitions: n.definitions,
        up: labelUp(p.y, others.flatMap((o) => (o ? [o.y] : []))),
        force: n.id === hot || near.has(n.id),
      };
    });
    tags.sort((a, b) => Number(b.force) - Number(a.force) || b.definitions - a.definitions);
    return { shown: placeLabels(tags), up: new Set(tags.filter((t) => t.up).map((t) => t.id)) };
  });

  const said = $derived(notices(map, drawn.unlisted));

  // The card of the picked dot.
  const picked = $derived(shown(ui.selected) ? (map.areas as Area[]).find((a) => a.area === ui.selected) : undefined);
  const incompatible = $derived(map.graph_proof === "incompatible");
  const guesses = $derived(drawn.lines.filter((l) => l.candidate && (l.a === ui.selected || l.b === ui.selected)).length);
  const value = (v: number | null) => (v === null ? "unavailable" : v);
  const side = getSide();
  let windowWidth = $state(innerWidth);
  let cardHeight = $state(0);
  const spot = $derived.by(() => {
    const p = picked && onScreen[picked.area];
    if (!p) return null;
    // The card clears the dot's label too.
    const label = drawn.nodes.find((n) => n.id === ui.selected)!.label;
    const dot = { ...p, r: Math.max(p.r, wide(label) / 2 - 8) };
    // Where the panel covers the page it also covers the right of the canvas.
    // The bottom row (folders, notes, zoom) stays clear.
    return cardSpot(dot, width, height - 36, 236, cardHeight, side.shown && overlays(windowWidth) ? 280 : 0);
  });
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
    const from = onScreen[a];
    const to = onScreen[b];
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
  let depthSelect = $state<HTMLSelectElement>();
  function setDepth(value: string) {
    // The view is taken down while the map loads: the control gets focus back after it.
    ui.refocus = true;
    ui.filter = true;
    call("set_depth", { depth: Number(value) });
  }
  onMount(() => {
    if (ui.refocus) depthSelect?.focus();
    ui.refocus = false;
  });
</script>

<svelte:window bind:innerWidth={windowWidth} />

<div class="graph-canvas" bind:clientWidth={width} bind:clientHeight={height}>
  <!-- The controls come first in the page: a keyboard reader does not pass every dot to reach them. -->
  <input id="graph-search" class="float" type="search" placeholder="Search folders" aria-label="Search folders" bind:value={ui.search}
    oninput={() => (ui.selected = null)} />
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
    <button id="graph-fit" onclick={() => (ui.camera = null)}>Fit</button>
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
  <svg id="graph" role="group" aria-label="Graph of code areas" {@attach sheet}>
    <defs>
      {#each ["graph-arrow", "graph-arrow-lit"] as id}
        <marker {id} viewBox="0 0 8 8" refX="7" refY="4" markerWidth="8" markerHeight="8" markerUnits="userSpaceOnUse" orient="auto-start-reverse">
          <path d="M0 0L8 4L0 8z" />
        </marker>
      {/each}
    </defs>
    {#each drawn.lines as l (`${l.a}\n${l.b}`)}
      {@const e = ends(l.a, l.b)}
      {@const lit = l.a === hot || l.b === hot}
      {@const arrow = lit ? "url(#graph-arrow-lit)" : "url(#graph-arrow)"}
      {#if e}
        <line x1={e.x1} y1={e.y1} x2={e.x2} y2={e.y2} data-a={l.a} data-b={l.b} data-candidate={l.candidate}
          class:candidate={l.candidate} class:lit class:dim={hot ? !lit : !matched.has(l.a) && !matched.has(l.b)}
          stroke-width={(l.candidate ? 0.75 : Math.min(4, 1 + Math.log2(l.weight) / 2)) + (lit ? 0.75 : 0)}
          marker-start={l.toA ? arrow : undefined} marker-end={l.toB ? arrow : undefined} />
      {/if}
    {/each}
    {#each drawn.nodes as n (n.id)}
      {@const p = onScreen[n.id]}
      {#if p}
        <g class="node g{color(n.group)}" class:picked={ui.selected === n.id} class:dim={faded(n.id)} data-area={n.id}
          transform="translate({p.x} {p.y})" role="button" tabindex="0" aria-label={n.id} aria-pressed={ui.selected === n.id}
          {@attach area(n.id)}>
          <title>{n.id}</title>
          {#if ui.selected === n.id}<circle class="ring" r={p.r + 4} />{/if}
          <circle class="dot" r={p.r} />
          <text class:off={!labels.shown.has(n.id)} y={labels.up.has(n.id) ? -p.r - 6 : p.r + 14}>{short(n.label)}</text>
        </g>
      {/if}
    {/each}
  </svg>
  {#if picked && spot}
    <!-- Narrow canvases have no room beside a dot: the card lies along the bottom. -->
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions (keys of the controls inside bubble here) -->
    <div id="graph-card" class="float" class:docked={width < 480} role="group" aria-label="Picked area" tabindex="-1"
      bind:offsetHeight={cardHeight} onkeydown={cardKeys}
      style:left={width < 480 ? null : `${spot.left}px`} style:top={width < 480 ? null : `${spot.top}px`}>
      <h3 class="mono" id="picked-title">{picked.area}</h3>
      <dl>
        <dt>files</dt><dd>{value(picked.files)}</dd>
        <dt>definitions</dt><dd>{value(picked.definitions)}</dd>
        {#if !incompatible}
          <dt>proven_in</dt><dd>{value(picked.proven_in)}</dd>
          <dt>proven_out</dt><dd>{value(picked.proven_out)}</dd>
          <dt>unresolved_calls</dt><dd>{value(picked.unresolved_calls)}</dd>
          <dt>Candidate links shown</dt><dd>{ui.candidates ? guesses : "hidden"}</dd>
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
