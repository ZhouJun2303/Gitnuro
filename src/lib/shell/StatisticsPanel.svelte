<script lang="ts">
  import { invoke } from "../perf";
  import { getShell } from "./context";
  import { bucket, dateAgo, defaultThreshold, grade, histogram, monthLabel, monthSeries, off, offRate, offset, pattern, percent, time, type Activity, type FileStats, type MonthSeries, type Person, type Schedule, type Ranked } from "./statistics";
  import StatisticsTimeline from "./StatisticsTimeline.svelte";
  import "./StatisticsPanel.css";

  let { path }: { path: string } = $props();
  const shell = getShell();
  const tr = (name: string, vars?: Record<string, string>) => shell.tr("statistics." + name, vars);
  const tabs = ["overview", "rhythm", "trend", "team", "files"];
  const slots = Array.from({ length: 49 }, (_, i) => i * 30);
  const weekdays = $derived(shell.tr("dialog.weekdays").split(" "));
  let tab = $state("overview");
  let compare = $state("");
  let same = $state(false);
  let half = $state(false);
  let threshold = $state(defaultThreshold);
  let focusMonth = $state<number>();
  let filters = $state(false);
  let refresh = $state(0);
  let scroller: HTMLDivElement;
  const defaults = () => ({
    period: "all", from: dateAgo(364), to: dateAgo(0), start: 540, end: 1080,
    manual: false, calendar: "auto", zone: "", clock: "", author: "", hideBots: false,
  });
  let options = $state(defaults());
  const custom = $derived(options.period === "custom");
  const invalid = $derived((custom && (!options.from || !options.to || options.from > options.to))
    || (options.manual && options.start >= options.end));
  const filterCount = $derived([options.author.trim(), options.hideBots, options.zone, options.clock, options.manual, options.calendar !== "auto"].filter(Boolean).length);
  const query = $derived({
    since: custom ? options.from : options.period === "all" ? null : dateAgo(Number(options.period) - 1, options.clock),
    until: custom ? options.to : options.period === "all" ? null : dateAgo(0, options.clock),
    asOf: options.period === "all" ? dateAgo(0, options.clock) : null,
    clock: options.clock ? Number(options.clock) : null,
    hours: options.manual ? [options.start, options.end] : null,
    china: options.calendar === "auto" ? null : options.calendar === "china",
    author: options.author.trim(), hideBots: options.hideBots, zone: options.zone ? Number(options.zone) : null,
  });
  const candidates = $derived(shell.dedupeRepos([compare, ...shell.repos, ...shell.settings.recent])
    .filter((item) => shell.jobKey(item) !== shell.jobKey(path)).slice(0, 100));

  async function browse() {
    const folder = await shell.browseFolder();
    if (!folder) return;
    same = shell.jobKey(folder) === shell.jobKey(path);
    if (!same) compare = folder;
  }

  // Independent effects keep the first result visible while the second loads.
  // Ignore stale completions and request file diffs only on first visit per sample.
  function source(getPath: () => string) {
    let data = $state.raw<Activity>();
    let error = $state("");
    let files = $state.raw<FileStats>();
    let fileError = $state("");
    let seen = $state(false);
    let page = $state(0);
    let people = $state.raw<Person[]>();
    let pageError = $state("");
    $effect(() => {
      const repo = getPath();
      const params = query;
      void refresh;
      data = undefined;
      page = 0;
      files = undefined;
      error = fileError = "";
      seen = false;
      if (!repo || invalid) return;
      let live = true;
      const timer = setTimeout(() => {
        void invoke<Activity>("repository_statistics", { path: repo, query: params })
          .then((result) => { if (live) data = result; })
          .catch((e) => { if (live) error = shell.message(e) || tr("changed"); });
      }, 110);
      return () => { live = false; clearTimeout(timer); };
    });
    $effect(() => {
      if (tab === "files" && data?.totals.total) seen = true;
    });
    $effect(() => {
      if (!seen || !data) return;
      let live = true;
      void invoke<FileStats>("repository_statistics", { path: getPath(), query: { ...query, files: true, expectedHead: data.head } })
        .then((result) => { if (live) files = result; })
        .catch((e) => { if (live) fileError = String(e).includes("statistics-head-changed") ? tr("changed") : shell.message(e) || tr("changed"); });
      return () => { live = false; };
    });
    $effect(() => {
      people = undefined;
      pageError = "";
      if (!page || !data) return;
      let live = true;
      void invoke<Person[]>("repository_statistics", { path: getPath(), query: { ...query, authorPage: page, expectedHead: data.head } })
        .then(rows => { if (live) people = rows; })
        .catch(() => { if (live) pageError = tr("changed"); });
      return () => { live = false; };
    });
    return {
      get people() { return page === 0 ? data?.authors : people; },
      get page() { return page; },
      get pageError() { return pageError; },
      showPage(value: number) { page = value; scroller.scrollTop = 0; },
      get path() { return getPath(); }, get data() { return data; }, get error() { return error; },
      get files() { return files; }, get fileError() { return fileError; },
    };
  }

  const primary = source(() => path);
  const secondary = source(() => compare);
  const columns = $derived(compare ? [primary, secondary] : [primary]);
  const zones = $derived([...new Set([...columns.flatMap((s) => s.data?.zones.map(([zone]) => String(zone)) ?? []), options.zone].filter(Boolean))]);
  const clocks = $derived([...new Set([
    ...Array.from({ length: 27 }, (_, i) => (i - 12) * 60),
    -570, -210, 210, 270, 330, 345, 390, 525, 570, 630, 765, 825,
    -new Date().getTimezoneOffset(), ...zones.map(Number), Number(options.clock),
  ])].filter(z => z >= -720 && z <= 840).sort((a, b) => a - b));
  const calendar = (a: Activity) => a.mixedCalendar ? "localCalendar" : a.china ? "china" : "weekends";
  const series = $derived(columns.flatMap((s, i) => s.data?.months.length
    ? [monthSeries(s.data, shell.folderName(s.path), i === 0 ? "A" : "B", threshold)] : []));
  function navigate(id: string, month?: number) {
    focusMonth = month;
    tab = id;
    scroller.scrollTop = 0;
  }
  const maxHeat = $derived(Math.max(1, ...columns.flatMap((s) => s.data?.heat.flat() ?? [])));
  const maxHour = $derived(Math.max(1, ...columns.flatMap((s) => s.data ? histogram(s.data, half) : [])));
  const format = $derived(new Intl.NumberFormat(shell.activeLocale, { maximumFractionDigits: 1 }));
  const num = (n: number) => format.format(n);
  const delta = (n: number) => (n >= 0.05 ? "+" : "") + num(Math.abs(n) < 0.05 ? 0 : n);
  function filterAuthor(value: string) {
    filters = true;
    options.author = value;
  }
</script>

{#snippet metric(label: string, value: string | number, hint = "")}
  <div class="stat-metric" title={hint}>
    <span>{tr(label)}</span><strong>{typeof value === "number" ? num(value) : value}</strong>
  </div>
{/snippet}

{#snippet ranking(label: string, rows: Ranked, total = 0)}
  {@const max = total || Math.max(1, ...rows.map(([, n]) => n))}
  <section class="stat-rank">
    <h3>{tr(label)}</h3>
    {#each rows as [name, count]}
      {@const text = label === "kinds" && name === "other" ? tr("other") : name}
      <div class="stat-rank-row">
        <span title={text}>{text}</span>
        <div class="stat-track"><i style:width={100 * count / max + "%"}></i></div>
        <b>{num(count)}</b>
        {#if total}<small>{percent(count, total)}</small>{/if}
      </div>
    {/each}
  </section>
{/snippet}

{#snippet overtimeRow(s: Schedule)}
  {@const end = s.hours[1]}
  {@const o = s.overtime}
  {#if o.workdays && end + 60 < 1440}
    <span>{tr("activeWorkdays", { n: num(o.workdays) })}</span>
    <span>{tr("lateOn", { time: time(end + 60), n: num(o.late) })}</span>
    {#if end + 150 < 1440}<span>{tr("lateOn", { time: time(end + 150), n: num(o.veryLate) })}</span>{/if}
  {:else}<span>{tr("nightDays")} {num(s.workload.nightDays)}</span>{/if}
{/snippet}

{#snippet rating(a: Activity)}
  {@const w = a.workload}
  {@const level = w.fatigue === null ? "" : grade(w.fatigue)}
  <section class="stat-rating" data-grade={level}>
    <div class="stat-verdict">
      <div class="stat-grade" style:--score={(w.fatigue === null ? 0 : 100 - w.fatigue) + "%"}>{level || "—"}</div>
      <div class="stat-advice">
        <div><b>{tr("jobScore")}{a.recent ? " · " + tr("all") : ""}</b> <strong>{w.fatigue === null ? "—" : 100 - w.fatigue + " / 100"}</strong></div>
        <h3>{tr(level ? "result" + level : "limited")}</h3>
        <span>{tr(level ? "tip" + level : "minSample")}</span>
      </div>
    </div>
    {#if w.fatigue !== null}
      {@const reasons = [
        ["lateRatio", w.lateDays, w.days], ["veryLateRatio", w.veryLateDays, w.days],
        ["nightsRatio", w.nightDays, w.days], ["restRatio", w.restDays, w.days], ["off", w.off, w.total],
      ] as const}
      <div class="stat-reasons">
        {#each reasons as [label, n, total]}
          {@const share = percent(n, total)}
          <div title={num(n) + " / " + num(total)}>
            <span>{tr(label)}</span><b>{share}</b>
            <div class="stat-track"><i style:width={share}></i></div>
          </div>
        {/each}
      </div>
    {/if}
    <div class="stat-overtime">
      {#if w.total}<div><b>{tr("eveningActivity")}</b>{@render overtimeRow(a)}</div>{/if}
      {#if a.recent}
        {@const recent = a.recent}
        {@const risk = recent.workload.fatigue}
        <button type="button" class="stat-recent" data-grade={risk === null ? "" : grade(risk)} onclick={() => options.period = "90"}>
          <b>{tr("daysAgo", { n: "90" })}</b>
          {#if risk !== null}
            <strong>{grade(risk)} · {100 - risk} / 100</strong>
            {@render overtimeRow(recent)}
          {:else}<span>{tr("few")}</span>{/if}
          <span class="stat-drill">{tr("viewPeriod")} →</span>
        </button>
      {/if}
    </div>
    <details><summary>{tr("scoreHelp")}</summary><p>{tr("weights")}</p><p>{tr("grades")}</p></details>
  </section>
{/snippet}

{#snippet overview(a: Activity, summary: MonthSeries)}
  {@const counts = histogram(a, half)}
  {@const peak = Math.max(...counts)}
  <div class="stat-metrics">
    {@render metric("commits", a.totals.total)}
    {@render metric("contributors", a.contributors)}
    {@render metric("days", a.days)}
    {@render metric("perDay", a.totals.total / a.days)}
    {@render metric("off", offRate(a.totals), tr("mixed") + " · " + off(a.totals))}
    {@render metric("index", a.totals.index, tr("indexNote"))}
  </div>
  {@render rating(a)}
  <button class="stat-insight" type="button" onclick={() => navigate("trend", summary.peak)} title={tr("severeRule", { n: String(threshold) })}>
    <span class="stat-ring" style:--share={percent(summary.count, summary.rows.size)}>{summary.count}</span>
    <span><strong>{tr("severeMonths")}</strong><small>{tr("activeMonths", { n: num(summary.rows.size) })}</small></span>
    {#if summary.peak !== undefined}
      <span><strong>{monthLabel(summary.peak)}</strong><small>{tr("peakMonth")} · {summary.rows.get(summary.peak)?.index}</small></span>
      <span><strong>{tr("monthsUnit", { n: num(summary.longest) })}</strong><small>{tr("longest")}</small></span>
    {:else}<small>{tr(summary.rows.size === summary.limited ? "limited" : "noSevere")}</small>{/if}
    <span class="stat-more">{tr("trend")} →</span>
  </button>
  <div class="stat-chart-head">
    <h3>{tr("hourly")}</h3>
    <small>{tr("peak")} {bucket(counts.indexOf(peak), half)} · {num(peak)}</small>
    <div class="stat-split">
      <button type="button" aria-pressed={!half} onclick={() => half = false}>{tr("hour")}</button>
      <button type="button" aria-pressed={half} onclick={() => half = true}>{tr("half")}</button>
    </div>
  </div>
  <div class="stat-chart">
    {#each counts as count, i}
      {@const title = bucket(i, half) + "–" + bucket(i+1, half) + " · " + num(count) + " (" + percent(count, a.totals.total) + ")"}
      <div title={title} role="img" aria-label={title}>
        <i style:height={count ? "max(2px, " + (count / maxHour * 100) + "%)" : "0"}></i>
      </div>
    {/each}
  </div>
  <div class="stat-axis">{#each [0,3,6,9,12,15,18,21] as hour}<span>{time(hour * 60).slice(0,2)}</span>{/each}</div>
  <div class="stat-chart-head">
    <h3>{tr("heat")}</h3>
    <small>{tr("streak")} · {num(a.streak)}</small>
  </div>
  <div class="stat-heat">
    {#each [1,2,3,4,5,6,0] as day}
      <span>{weekdays[day]}</span>
      {#each a.heat[day] as count, hour}
        {@const title = weekdays[day] + " " + time(hour * 60) + " · " + num(count)}
        <i role="img" aria-label={title} title={title} style:--intensity={(count ? 15 + 85 * Math.sqrt(count / maxHeat) : 0) + "%"}></i>
      {/each}
      <b>{num(a.heat[day].reduce((sum, c) => sum + c, 0))}</b>
    {/each}
    <span></span>
    {#each [0,3,6,9,12,15,18,21] as hour}<small>{time(hour*60).slice(0,2)}</small>{/each}
  </div>
  {@render ranking("kinds", a.kinds, a.totals.total)}
  {#if a.scopes.length}
    <h3>{tr("scopes")}</h3>
    <div class="stat-table">
      <table>
        <thead><tr><th>{tr("scopeName")}</th><th>{tr("commits")}</th><th>feat</th><th>fix</th><th>{tr("other")}</th></tr></thead>
        <tbody>
          {#each a.scopes as [scope, counts]}
            <tr>
              <td><span class="stat-scope" title={scope}>{scope}</span></td>
              <td>{num(counts.total)}</td><td>{num(counts.feat)}</td><td>{num(counts.fix)}</td>
              <td>{num(counts.total - counts.feat - counts.fix)}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}
{/snippet}

{#snippet rhythm(a: Activity)}
  {@const c = a.totals}
  <div class="stat-metrics">
    {@render metric("index", c.index)}
    {@render metric("off", offRate(c))}
    {@render metric("night", percent(c.night, c.total))}
  </div>
  <div class="stat-chart-head">
    <h3 title={tr("patternNote")}>{tr(pattern(a))}</h3>
    <small>{tr("window")} · {a.hours.map(time).join("–")}</small>
  </div>
  {#if !options.manual && a.confidence < 60}
    <p class="stat-warning">{!a.samples ? tr("fallback") + " " : ""}{tr("uncertainty", { range: a.alternative.join("–") })}</p>
  {/if}
  <dl>
    {#if !options.manual && a.samples}<dt>{tr("first")}</dt><dd>{a.firstWindow.map(time).join("–")}</dd>{/if}
    <dt>{tr("last")}</dt><dd>{time(a.medianLast)}</dd>
    <dt>{tr("span")}</dt><dd>{time(a.medianSpan)}</dd>
    <dt>{tr("nightDays")}</dt><dd>{num(a.nightDays)}</dd>
    <dt>{tr("restDays")}</dt><dd>{num(a.restDays)}</dd>
    <dt>{tr("sustained")}</dt><dd>{num(a.sustainedDays)}</dd>
  </dl>
  <p>{tr("spanNote")}</p>
  {@render ranking("work", [[tr("inHours"), c.total - off(c)], [tr("early"), c.early], [tr("late"), c.late], [tr("rest"), c.rest]], c.total)}
  {@render ranking("afterShift", [1,2,3,4,5,6,0].map((d) => [weekdays[d], a.afterShift[d]]), c.late)}
  {@render ranking("nightSlots", ["21:00–23:00", "23:00–24:00", "00:00–02:00", "02:00–06:00"].map((label, i) => [label, a.nightSlots[i]]), a.days)}
  {@render ranking("zones", a.zones.filter(([zone]) => !options.zone || options.zone === String(zone)).map(([z, n]) => [offset(z), n]), c.total)}
  {#if !options.zone && a.zones.length > 1}<p>{tr("multiple")}</p>{/if}
  <details open><summary>{tr("formula")}</summary><p>{tr("method")}</p><p>{tr("indexNote")}</p><p>{tr("patternNote")}</p></details>
{/snippet}

{#snippet team(a: Activity, repo: ReturnType<typeof source>)}
  {@const pages = Math.ceil(a.contributors / a.authors.length)}
  <div class="stat-chart-head">
    <h3>{tr("fatigue")}</h3>
    <small>{num(a.contributors)} {tr("contributors")}</small>
    {#if pages > 1}
      <button type="button" disabled={!repo.page} onclick={() => repo.showPage(repo.page - 1)}>{tr("previousPage")}</button>
      {repo.page + 1} / {pages}
      <button type="button" disabled={repo.page + 1 >= pages} onclick={() => repo.showPage(repo.page + 1)}>{tr("nextPage")}</button>
    {/if}
  </div>
  {#if repo.pageError}<p class="dialog-error" role="alert">{repo.pageError}</p>
  {:else if repo.people}
    <div class="stat-table stat-people">
      <table>
        <thead><tr><th>{tr("name")}</th><th>{tr("commits")}</th><th>{tr("share")}</th><th>{tr("off")}</th><th>{tr("night")}</th><th>{tr("fatigue")}</th></tr></thead>
        <tbody>
          {#each repo.people as person}
            {@const c = person.counts}
            {@const w = person.workload}
            {@const level = w.fatigue === null ? "" : grade(w.fatigue)}
            <tr>
              <td>
                <button type="button" title={person.name + " · " + person.email} onclick={() => filterAuthor(person.email || person.name)}>{person.name || person.email}</button>
                <small>{offset(person.minZone)}{person.maxZone !== person.minZone ? " … " + offset(person.maxZone) : ""}</small>
              </td>
              <td>{num(c.total)}</td><td>{percent(c.total, a.totals.total)}</td><td>{offRate(c)}</td><td>{num(c.night)}</td>
              <td>
                {#if w.fatigue !== null}
                  <div class="stat-fatigue" data-grade={level}>
                    <b>{tr("risk" + level)} · {w.fatigue}</b>
                    <div class="stat-track"><i style:width={w.fatigue + "%"}></i></div>
                  </div>
                {:else}<small>{tr(person.bot ? "bot" : "few")}</small>{/if}
                {#if !person.bot}<small>{tr("personDays", { a: num(w.days), l: num(w.lateDays), v: num(w.veryLateDays), n: num(w.nightDays), r: num(w.restDays) })}</small>{/if}
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {:else}<p role="status">{tr("loading")}</p>{/if}
  <p>{tr("top")}</p>
  <p>{tr("weights")}</p>
{/snippet}

{#snippet fileView(f: FileStats)}
  <p>{tr("fileScope", { n: num(f.sampled) })}</p>
  <div class="stat-metrics stat-files">
    {@render metric("touched", f.files)}
    {@render metric("added", "+" + num(f.added))}
    {@render metric("deleted", "−" + num(f.deleted))}
    {@render metric("binary", f.binary)}
  </div>
  {#if f.files}
    {@render ranking("folders", f.folders)}
    {@render ranking("paths", f.hot)}
  {:else}<p>{tr("noFiles")}</p>{/if}
{/snippet}

<div class="stat-panel" class:comparing={!!compare}>
  <div class="stat-title">
    <h2>{shell.tr("chrome.stats")}</h2>
    <span>{tr("scope")} · {options.clock ? offset(Number(options.clock)) : tr("authorClock")}</span>
  </div>
  <div class="stat-controls">
    <select aria-label={tr("period")} bind:value={options.period}>
      <option value="all">{tr("all")}</option>
      {#each ["30","90","365"] as n}<option value={n}>{tr("daysAgo", { n })}</option>{/each}
      <option value="custom">{tr("custom")}</option>
    </select>
    <button type="button" class="text-button" class:on={filters || !!filterCount} aria-expanded={filters} onclick={() => filters = !filters}>{tr("filters")}{filterCount ? " · " + filterCount : ""}</button>
    <select class="stat-compare" aria-label={tr("compare")} title={compare || tr("compare")} bind:value={compare} onchange={() => same = false}>
      <option value="">{compare ? tr("remove") : tr("compare")}</option>
      {#each candidates as repo (repo)}<option value={repo}>{shell.folderName(repo)} · {repo}</option>{/each}
    </select>
    {#if shell.inApp()}<button class="text-button" type="button" onclick={browse}>{shell.tr("dialog.browse")}</button>{/if}
    <button class="text-button" type="button" onclick={() => refresh++}>{shell.tr("chrome.refresh")}</button>
  </div>
  {#if custom || filters}
    <div class="stat-options">
      {#if custom}
        <input type="date" aria-label={tr("from")} bind:value={options.from} />
        <input type="date" aria-label={tr("to")} bind:value={options.to} />
      {/if}
      {#if filters}
        <input type="search" aria-label={tr("author")} placeholder={tr("author")} bind:value={options.author} maxlength="256" />
        <select title={tr("allZones")} aria-label={tr("allZones")} bind:value={options.zone}>
          <option value="">{tr("allZones")}</option>
          {#each zones as zone}<option value={zone}>{offset(Number(zone))}</option>{/each}
        </select>
        <label class="check"><input type="checkbox" bind:checked={options.hideBots} />{tr("noBots")}</label>
        <select aria-label={tr("calendar")} title={tr("calendarAuto")} bind:value={options.calendar}>
          <option value="auto">{tr("detect")}</option><option value="china">{tr("china")}</option><option value="weekends">{tr("weekends")}</option>
        </select>
        <select aria-label={tr("window")} bind:value={options.manual}>
          <option value={false}>{tr("auto")}</option><option value={true}>{tr("manual")}</option>
        </select>
        {#if options.manual}
          <select aria-label={tr("start")} bind:value={options.start}>
            {#each slots.slice(0,-1) as value}<option {value}>{time(value)}</option>{/each}
          </select>
          <select aria-label={tr("end")} bind:value={options.end}>
            {#each slots.slice(1) as value}<option {value}>{time(value)}</option>{/each}
          </select>
        {/if}
        <label class="stat-clock">{tr("clock")}
          <select aria-label={tr("clock")} bind:value={options.clock}>
            <option value="">{tr("authorClock")}</option>
            {#each clocks as zone}<option value={String(zone)}>{offset(zone)}</option>{/each}
          </select>
        </label>
        <small>{tr("zoneNote")}</small>
      {/if}
      <button class="text-button" type="button" onclick={() => { options = defaults(); threshold = defaultThreshold; }}>{tr("reset")}</button>
    </div>
  {/if}
  {#if same}<p class="stat-warning">{tr("same")}</p>{/if}
  <div class="stat-tabs">
    {#each tabs as id}
      <button type="button" data-stat-tab={id} aria-pressed={tab === id} onclick={() => navigate(id)}>{tr(id)}</button>
    {/each}
  </div>
  <div class="stat-scroll" bind:this={scroller} data-statistics-ready={primary.data ? "" : undefined}>
    {#if invalid}
      <p class="dialog-error" role="alert">{tr("rangeError")}</p>
    {:else}
      {#if compare && primary.data?.totals.total && secondary.data?.totals.total}
        {@const a = primary.data}
        {@const b = secondary.data}
        <div class="stat-delta">
          <b>{tr("delta")}</b>
          <span>{tr("commits")} <b>{delta(a.totals.total - b.totals.total)}</b></span>
          <span>{tr("days")} <b>{delta(a.days - b.days)}</b></span>
          <span>{tr("off")} <b>{delta(100 * (off(a.totals)/a.totals.total - off(b.totals)/b.totals.total))} {tr("points")}</b></span>
          <span>{tr("index")} <b>{delta(a.totals.index - b.totals.index)}</b></span>
          {#if a.workload.fatigue !== null && b.workload.fatigue !== null}
            <span>{tr("jobScore")} <b>{delta(b.workload.fatigue - a.workload.fatigue)}</b></span>
          {/if}
        </div>
        {#if calendar(a) !== calendar(b) || a.hours[0] !== b.hours[0] || a.hours[1] !== b.hours[1]}
          <p class="stat-warning">{tr("mismatch")}</p>
        {/if}
      {/if}
      <div class="stat-columns">
        {#each columns as source, i (source.path)}
          {@const a = source.data}
          <article class="stat-column" class:second={i === 1}>
            <header>
              {#if compare}<b>{i === 0 ? "A" : "B"}</b>{/if}
              <strong title={source.path}>{shell.folderName(source.path)}</strong>
              {#if a?.first}<small>{a.first} – {a.last}</small>{/if}
            </header>
            {#if source.error}
              <p class="dialog-error" role="alert">{source.error}</p>
            {:else if a}
              {#if a.shallow || a.truncated}
                <p class="stat-warning">{[a.shallow && tr("shallow"), a.truncated && tr("truncated", { n: num(a.sampled) })].filter(Boolean).join(" · ")}</p>
              {/if}
              {#if !a.totals.total}
                <p class="stat-empty">{tr(a.head ? "empty" : "unborn")}</p>
              {:else}
                <div class="stat-meta">
                  <span title={a.head}>{a.head.slice(0, 8)}</span>
                  <span>{a.hours.map(time).join("–")} · {tr(calendar(a))}</span>
                  {#if !options.manual}<span class:stat-warning={a.confidence < 60}>{tr("sample", { n: num(a.samples), p: num(a.confidence) })}</span>{/if}
                </div>
                {#if tab === "overview"}{@render overview(a, series.find(s => s.id === (i === 0 ? "A" : "B"))!)}
                {:else if tab === "rhythm"}{@render rhythm(a)}
                {:else if tab === "team"}{@render team(a, source)}
                {:else if tab === "files"}
                  {#if source.fileError}<p class="dialog-error" role="alert">{source.fileError}</p>
                  {:else if source.files}{@render fileView(source.files)}
                  {:else}<p role="status">{tr("loadingFiles")}</p>{/if}
                {/if}
              {/if}
            {:else}<p role="status">{tr("loading")}</p>{/if}
          </article>
        {/each}
      </div>
      {#if tab === "trend" && series.length}
        <StatisticsTimeline bind:threshold {series} {focusMonth} {tr} {num} {delta} />
      {/if}
    {/if}
  </div>
  <div class="stat-foot">
    <span>{tr("note")}</span>
    <button class="text-button" type="button" onclick={() => shell.dialog = null}>{shell.tr("chrome.close")}</button>
  </div>
</div>
