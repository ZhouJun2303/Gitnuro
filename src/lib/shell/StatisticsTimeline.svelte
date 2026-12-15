<script lang="ts">
  import { onDestroy } from "svelte";
  import { on } from "svelte/events";
  import { amount, monthlyMetrics, monthLabel, off, offRate, percent, severe, sufficient,
    type Month, type MonthlyMetric, type MonthSeries } from "./statistics";

  let { series, threshold = $bindable(), focusMonth, tr, num, delta }: {
    series: MonthSeries[];
    threshold: number;
    focusMonth?: number;
    tr: (key: string, vars?: Record<string, string>) => string;
    num: (n: number) => string;
    delta: (n: number) => string;
  } = $props();

  const uid = $props.id();
  const keys = $derived([...new Set(series.flatMap(s => [...s.rows.keys()]))].sort((a, b) => b - a));
  const first = $derived(keys[keys.length - 1]);
  const last = $derived(keys[0]);
  const clamp = (n: number, min: number, max: number) => Math.min(max, Math.max(min, n));
  const color = (id: string) => id === "A" ? "var(--primary-series)" : "var(--secondary-series)";
  let metric = $state<MonthlyMetric>("index");
  let width = $state(760);
  let position = $state<number>();
  let selected = $state<number>();
  let plot: HTMLDivElement;
  const size = $derived(Math.min(last - first + 1, width < 600 ? 6 : 12));
  const end = $derived(last - size + 1);
  const start = $derived(clamp(position ?? (focusMonth === undefined ? end : focusMonth - Math.floor(size / 2)), first, end));
  const months = $derived(Array.from({ length: size }, (_, i) => start + i));
  const active = $derived(clamp(selected ?? focusMonth ?? last, start, start + size - 1));
  const step = $derived(width / size);
  const bars = $derived(metric !== "index" && metric !== "off");
  const ceiling = $derived.by(() => {
    if (metric === "index") return 300;
    if (metric === "off") return 100;
    let max = 1;
    for (const s of series) for (const c of s.rows.values()) max = Math.max(max, amount(c, metric));
    return 4 * Math.ceil(max / 4);
  });
  const ticks = $derived(metric === "index" ? [...new Set([0, 100, 200, 300, threshold])] : Array.from({ length: 5 }, (_, i) => i * ceiling / 4));
  const span = $derived(last - first + 1);
  // Aggregate to at most 180 bars per series. Only the thumb moves while sliding.
  const preview = $derived(series.map(s => {
    const bins = new Float32Array(Math.min(span, 180));
    for (const [key, c] of s.rows) {
      const i = Math.floor((key - first) * bins.length / span);
      bins[i] = Math.max(bins[i], amount(c, metric));
    }
    const path = Array.from(bins, (n, i) => n ? "M" + (i + .5) + ",28v-" + (n * 26 / ceiling) : "").join("");
    return { path, id: s.id, length: bins.length };
  }));
  const x = (i: number) => (i + 0.5) * step;
  const y = (n: number) => 146 - n / ceiling * 134;
  const value = (n: number) => num(n) + (metric === "off" ? "%" : "");
  const barWidth = $derived(clamp(step * 0.68 / series.length, 3, 28));
  function tooltip(key: number) {
    return [monthLabel(key), ...series.map(s => {
      const c = s.rows.get(key);
      return s.name + " · " + tr(metric) + " " + (c ? value(amount(c, metric)) : "—");
    })].join("\n");
  }

  // A fixed-size window keeps rendering work independent of repository age.
  function jump(key: number) {
    selected = key;
    position = key - Math.floor(size / 2);
    plot.scrollIntoView({ block: "nearest" });
  }
  function slide(to: number) {
    const offset = active - start;
    position = clamp(to, first, end);
    selected = position + offset;
  }
  let frame = 0, pending = 0;
  function schedule(to: number) {
    pending = to;
    if (!frame) frame = requestAnimationFrame(() => {
      frame = 0;
      slide(pending);
    });
  }
  onDestroy(() => cancelAnimationFrame(frame));

  let drag: { x: number; start: number } | undefined;
  let moved = false;
  function begin(e: PointerEvent & { currentTarget: HTMLButtonElement }) {
    if (e.button !== 0) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    drag = { x: e.clientX, start };
    moved = false;
  }
  function move(e: PointerEvent) {
    if (!drag || first === end) return;
    const offset = Math.round((drag.x - e.clientX) / step);
    if (offset) moved = true;
    if (moved) schedule(drag.start + offset);
  }
  function horizontalScroll(node: HTMLElement) {
    let distance = 0;
    const dispose = on(node, "wheel", (e) => {
      if (e.ctrlKey || first === end || (!e.shiftKey && Math.abs(e.deltaX) <= Math.abs(e.deltaY))) return;
      e.preventDefault();
      distance += (e.deltaX || e.deltaY) * (e.deltaMode === 1 ? 16 : 1);
      const shift = Math.trunc(distance / step);
      if (shift) {
        distance -= shift * step;
        schedule((frame ? pending : start) + shift);
      }
    }, { passive: false });
    return { destroy: dispose };
  }

  let ranked = $state(true);
  let order = $state<MonthlyMetric>("index");
  let page = $state(0);
  const pageSize = 10;
  const ordered = $derived.by(() => {
    if (!ranked) return keys;
    const scores = new Map<number, number>();
    for (const s of series) for (const [key, c] of s.rows) {
      if (severe(c, threshold)) scores.set(key, Math.max(scores.get(key) ?? 0, amount(c, order)));
    }
    return [...scores.keys()].sort((a, b) => scores.get(b)! - scores.get(a)! || b - a);
  });
  const pages = $derived(Math.ceil(ordered.length / pageSize));
  const current = $derived(clamp(page, 0, Math.max(0, pages - 1)));
  function breakdown(c: Month): [string, number, string][] {
    return [["inHours", c.total - off(c), "var(--series)"], ["early", c.early, "#9574d7"],
      ["late", c.late, "#e49b37"], ["rest", c.rest, "var(--hot)"]];
  }
</script>

<div class="timeline">
  <div class="toolbar">
    <div class="stat-split">
      {#each monthlyMetrics as choice}
        <button type="button" data-metric={choice} aria-pressed={metric === choice} onclick={() => metric = choice}>{tr(choice)}</button>
      {/each}
    </div>
    <div class="pager">
      <button type="button" aria-label={tr("previous")} disabled={start === first} onclick={() => slide(start - size)}>‹</button>
      <b>{monthLabel(start)}{#if size > 1} – {monthLabel(start + size - 1)}{/if}</b>
      <button type="button" aria-label={tr("next")} disabled={start === end} onclick={() => slide(start + size)}>›</button>
    </div>
  </div>
  <div class="legend">
    {#each series as s}
      <button type="button" style:--series={color(s.id)} disabled={s.peak === undefined}
        onclick={() => s.peak !== undefined && jump(s.peak)} title={s.name}>
        <b>{s.id} · {s.name}</b>
        <span>{tr("severeMonths")} <strong>{s.count}</strong> / {s.rows.size}</span>
        {#if s.peak !== undefined}<span>{tr("peakMonth")} {monthLabel(s.peak)} ↗</span>{/if}
      </button>
    {/each}
    <select aria-label={tr("threshold")} title={tr("threshold")} bind:value={threshold} onchange={() => page = 0}>
      {#each [100, 150, 200, 250] as value}
        <option {value}>{tr("index")} ≥ {value}</option>
      {/each}
    </select>
  </div>

  <div class="graph" bind:this={plot} bind:clientWidth={width} use:horizontalScroll>
    {#each ticks as tick}
      <span class="tick" class:threshold={metric === "index" && tick === threshold} style:top={y(tick) + "px"}>{value(tick)}</span>
    {/each}
    <svg width="100%" height="156" aria-hidden="true">
      {#each series as s, j}
        <g style:--series={color(s.id)} data-series={s.id}>
          <defs>
            <linearGradient id={uid + s.id} x1="0" x2="0" y1="0" y2="1" gradientUnits="objectBoundingBox">
              <stop offset="0%" stop-color="var(--series)" stop-opacity=".22"/>
              <stop offset="100%" stop-color="var(--series)" stop-opacity=".015"/>
            </linearGradient>
          </defs>
          {#each months as key, i}
            {@const c = s.rows.get(key)}
            {@const prev = s.rows.get(key - 1)}
            {#if c}
              {@const top = y(amount(c, metric))}
              {#if bars}
                {@const left = x(i) + barWidth * (j - series.length / 2)}
                <rect x={left + 1} y={top} width={barWidth - 2} height={146 - top} rx="3" fill="var(--series)" opacity={key === active ? 1 : .82} />
              {:else if i && prev}
                {@const line = "M" + x(i-1) + "," + y(amount(prev, metric)) + " L" + x(i) + "," + top}
                <path d={line + " V146 H" + x(i-1) + "Z"} fill={"url(#" + uid + s.id + ")"} />
                <path d={line} stroke="var(--series)" stroke-width="2.25" stroke-linecap="round" fill="none"/>
              {/if}
            {/if}
          {/each}
          {#each months as key, i}
            {@const c = s.rows.get(key)}
            {#if c}
              <circle cx={x(i) + (bars ? barWidth * (j - (series.length - 1) / 2) : 0)}
                cy={y(amount(c, metric))} r={key === active ? 5 : 3.5}
                fill={severe(c, threshold) ? "var(--hot)" : sufficient(c) ? "var(--series)" : "var(--elevated)"}
                stroke={sufficient(c) ? "var(--elevated)" : "var(--series)"} stroke-width="1.5" />
            {/if}
          {/each}
        </g>
      {/each}
    </svg>
    <div class="targets">
      {#each months as key}
        <button type="button" data-month={monthLabel(key)} aria-pressed={active === key} aria-label={tooltip(key)} title={tooltip(key)}
          onpointerdown={begin} onpointermove={move} onlostpointercapture={() => drag = undefined}
          onclick={e => { if (!moved || !e.detail) selected = key; }}>
          {monthLabel(key)}
        </button>
      {/each}
    </div>
  </div>
  {#if first !== end}
    <div class="slider">
      <button type="button" onclick={() => jump(first)}>{tr("earliest")} · {monthLabel(first)}</button>
      <div class="preview" style:--size={size / span * 100 + "%"}>
        {#each preview as row}
          <svg width="100%" height="28" viewBox={"0 0 " + row.length + " 28"} preserveAspectRatio="none" aria-hidden="true">
            <path d={row.path} stroke={color(row.id)} stroke-width=".77" opacity=".45" />
          </svg>
        {/each}
        <input type="range" aria-label={tr("slide")} title={tr("slide")} min={first} max={end}
          value={start} aria-valuetext={monthLabel(start)} oninput={e => schedule(e.currentTarget.valueAsNumber)} />
      </div>
      <button type="button" onclick={() => jump(last)}>{monthLabel(last)} · {tr("latest")}</button>
    </div>
  {/if}
  <small>{tr("severeRule", { n: String(threshold) })}</small>

  <div class="cards">
    {#each series as s}
      {@const c = s.rows.get(active)}
      {@const prev = s.rows.get(active - 1)}
      <section style:--series={color(s.id)} data-detail={monthLabel(active)}>
        <header>
          <b>{s.id} · {monthLabel(active)}</b>
          {#if c}
            {#if severe(c, threshold)}<em>{tr("severeMonths")}</em>{:else if !sufficient(c)}<small>{tr("few")}</small>{/if}
            <strong>{tr("index")} {c.index}</strong>
            <small>{tr("mom")} {prev ? delta(c.index - prev.index) : "—"}</small>
          {/if}
        </header>
        {#if c}
          <div class="facts">
            <span>{tr("commits")} <b>{num(c.total)}</b></span>
            <span>{tr("days")} <b>{c.days}</b></span>
            <span>{tr("off")} <b>{offRate(c)}</b></span>
            <span>{tr("offDays")} <b>{c.offDays}</b></span>
            <span>{tr("night")} <b>{num(c.night)}</b></span>
            <span>{tr("nightDays")} <b>{c.nightDays}</b></span>
            <span>{tr("restDays")} <b>{c.restDays}</b></span>
          </div>
          <div class="stack">
            {#each breakdown(c) as [label, n, fill]}
              <i style:background={fill} style:width={percent(n, c.total)} title={tr(label) + " · " + percent(n, c.total)}></i>
            {/each}
          </div>
          <div class="parts">
            {#each breakdown(c) as [label, n, fill]}
              <span><i style:background={fill}></i>{tr(label)} {num(n)}</span>
            {/each}
          </div>
        {:else}<small>{tr("inactive")}</small>{/if}
      </section>
    {/each}
  </div>

  <div class="toolbar">
    <div class="stat-split">
      {#each [true, false] as mode}
        <button type="button" aria-pressed={ranked === mode} onclick={() => { page = 0; ranked = mode; }}>{tr(mode ? "severeOnly" : "allMonths")}</button>
      {/each}
    </div>
    {#if ranked}
      <select aria-label={tr("order")} bind:value={order} onchange={() => page = 0}>
        {#each monthlyMetrics as choice}<option value={choice}>{tr(choice)} ↓</option>{/each}
      </select>
    {/if}
    {#if pages > 1}
      <div class="pager">
        <button type="button" aria-label={tr("previousPage")} disabled={!current} onclick={() => page = current - 1}>‹</button>
        {current + 1} / {pages}
        <button type="button" aria-label={tr("nextPage")} disabled={current + 1 === pages} onclick={() => page = current + 1}>›</button>
      </div>
    {/if}
  </div>
  {#if ordered.length}
    <div class="stat-table">
      <table>
        <thead>
          {#if series.length > 1}
            <tr>
              <th></th>
              {#each series as s}
                <th colspan="7" scope="colgroup" style:color={color(s.id)}><span>{s.id} · {s.name}</span></th>
              {/each}
            </tr>
          {/if}
          <tr>
            <th>{tr("month")}</th>
            {#each series as s}
              {#each ["index","commits","off","rest","nightDays","restDays","offDays"] as key}
                <th class:divider={s.id === "B" && key === "index"}>{tr(key)}{key === "rest" ? " %" : ""}</th>
              {/each}
            {/each}
          </tr>
        </thead>
        <tbody>
          {#each ordered.slice(current * pageSize, (current + 1) * pageSize) as key}
            <tr class:chosen={key === active}>
              <td><button type="button" onclick={() => jump(key)}>{monthLabel(key)} ↗</button></td>
              {#each series as s}
                {@const c = s.rows.get(key)}
                {#if c}
                  <td class:divider={s.id === "B"} class:high={severe(c, threshold)} title={sufficient(c) ? tr("indexNote") : tr("few")}>{c.index}{sufficient(c) ? "" : "*"}</td>
                  <td>{num(c.total)}</td><td>{offRate(c)}</td><td>{percent(c.rest, c.total)}</td><td>{c.nightDays}</td><td>{c.restDays}</td><td>{c.offDays}</td>
                {:else}<td class:divider={s.id === "B"} colspan="7">—</td>{/if}
              {/each}
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {:else}<p>{tr("noSevere")}</p>{/if}
  <small>* {tr("few")} · {tr("monthNote")}</small>
</div>

<style>
  .timeline { container-type: inline-size; display: grid; grid-template-columns: minmax(0, 1fr); gap: 10px; padding-bottom: 16px; }
  .toolbar, .pager, .legend, .legend button, .slider, header, .parts, .facts {
    display: flex;
    align-items: center;
    gap: 6px 10px;
    flex-wrap: wrap;
  }
  .toolbar { padding-top: 4px; border-top: 1px solid var(--line); }
  .toolbar .stat-split { flex-wrap: wrap; }
  .stat-split button { padding: 5px 8px; font-size: 12px; }
  .stat-split button:hover { color: var(--text); }
  .legend select { margin-left: auto; }
  .toolbar select, .legend select { width: auto; font-size: 11px; height: 28px; padding-block: 0; }
  .pager { margin-left: auto; color: var(--text-secondary); }
  .pager b { font-weight: 550; }
  .slider button, .pager button, .legend button, .targets button {
    padding: 0;
    font: inherit;
    color: var(--text-secondary);
    background: transparent;
    cursor: pointer;
    border: 0;
  }
  .pager button { font-size: 18px; width: 26px; height: 24px; line-height: 1; border-radius: var(--radius-sm); background: var(--field); }
  .pager button:disabled { opacity: .35; cursor: default; }
  .pager button:enabled:hover, .slider button:hover { color: var(--text); background: var(--hover); }
  .legend { gap: 8px 25px; }
  .legend button { min-width: 0; font-size: 11.5px; }
  .legend button:disabled { cursor: default; }
  .legend button:enabled:hover span:last-child { text-decoration: underline; }
  .legend b { color: var(--series); max-width: 32cqw; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .legend b::before { content: ""; display: inline-block; width: 15px; height: 3px; background: var(--series); margin: 0 5px 3px 0; border-radius: 3px; }
  strong { color: var(--text); font-weight: 600; }
  .graph { margin: 0 0 0 42px; height: 174px; position: relative; }
  .tick { position: absolute; width: 100%; text-indent: -42px; line-height: 0; border-top: 1px solid var(--line); color: var(--text-secondary); font-size: 10.5px; }
  .threshold { border-top: 1px dashed color-mix(in srgb, var(--hot) 55%, transparent); color: var(--hot); }
  svg { position: relative; overflow: visible; }
  .targets { position: absolute; inset: 0; display: flex; touch-action: pan-y; }
  .targets button {
    flex: 1;
    display: flex;
    align-items: end;
    justify-content: center;
    cursor: grab;
    min-width: 0;
    color: var(--text-secondary);
    white-space: nowrap;
    border-radius: 6px;
    font-size: 10.5px;
    padding-bottom: 3px;
  }
  .targets button:active { cursor: grabbing; }
  .targets button:hover { background: var(--field); }
  .targets button[aria-pressed="true"] { color: var(--text); font-weight: 650; background: color-mix(in srgb, var(--primary-series) 9%, transparent); }
  .slider { font-size: 11px; flex-wrap: nowrap; }
  .preview { flex: 1; position: relative; height: 28px; min-width: 40px; background: var(--field); border-radius: 4px; }
  .preview svg, .preview input { position: absolute; inset: 0; }
  .preview input { width: 100%; height: 100%; margin: 0; appearance: none; background: transparent; cursor: ew-resize; }
  .preview input::-webkit-slider-thumb {
    appearance: none;
    height: 28px;
    width: max(10px, var(--size));
    border-radius: 4px;
    border: solid var(--primary-series);
    border-width: 1px 3px;
    background: color-mix(in srgb, var(--primary-series) 12%, transparent);
  }
  .slider button { white-space: nowrap; }
  .cards { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 380px), 1fr)); gap: 12px; }
  section {
    display: grid;
    align-content: start;
    gap: 10px;
    padding: 12px 14px;
    background: linear-gradient(120deg, color-mix(in srgb, var(--series) 7%, transparent), var(--field));
    border-radius: var(--radius);
    border: 1px solid var(--line);
  }
  header b { color: var(--series); font-size: 13px; }
  header strong { margin-left: auto; }
  em { color: var(--hot); font-size: 11px; font-style: normal; font-weight: 550; padding: 2px 6px; background: color-mix(in srgb, var(--hot) 10%, transparent); border-radius: 5px; }
  .facts, .parts { color: var(--text-secondary); font-size: 11.5px; gap: 5px 14px; }
  .facts b { color: var(--text); font-size: 12px; }
  .stack { display: flex; height: 8px; border-radius: 5px; overflow: hidden; }
  .parts i { display: inline-block; width: 8px; height: 8px; margin-right: 5px; border-radius: 2px; }
  .stat-table [colspan] { text-align: center; }
  .stat-table th span { display: block; max-width: 34cqw; margin: auto; overflow: hidden; text-overflow: ellipsis; font-weight: 600; }
  .stat-table .divider, .stat-table th[colspan]:last-child { border-left: 1px solid var(--line); }
  .stat-table button { color: var(--primary-series); max-width: none; }
  .stat-table button:hover { text-decoration: underline; }
  .stat-table :is(td, th) { padding: 7px 6px; }
  .stat-table .high { color: var(--hot); font-weight: 650; }
  .chosen { background: var(--field); }
  @container (max-width: 390px) {
    .graph { margin-left: 32px; }
    .tick { text-indent: -32px; }
    .targets button { font-size: 9px; }
    .slider { gap: 4px; font-size: 10px; }
  }
</style>
