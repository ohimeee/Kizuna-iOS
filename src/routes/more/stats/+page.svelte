<script lang="ts">
  import { goBack } from "$lib/androidBack";
  // Statistics: library numbers, screen time, the reading-activity calendar and top lists.
  import { onMount } from "svelte";
  import Icon from "$lib/components/Icon.svelte";
  import { flushUsage } from "$lib/usage.svelte";
  import { loadStats, usageTotal, CAL_WEEKS_MAX, MIN_WEEKS, type StatsView } from "$lib/statsView";
  import { calendar, duration, level, niceMinutes } from "$lib/stats";
  import { isMobile } from "$lib/platform";

  const device = isMobile ? "this device" : "this PC";

  let v = $state<StatsView | null>(null);
  let error = $state<string | null>(null);

  onMount(async () => {
    try {
      await flushUsage(); // so today's screen time includes the last minute
      v = await loadStats();
    } catch (e) {
      error = String(e);
    }
  });

  const n = (x: number) => x.toLocaleString();
  const shortDay = (key: string) => {
    const [y, m, d] = key.split("-").map(Number);
    return new Date(y, m - 1, d).toLocaleDateString(undefined, { weekday: "short", month: "short", day: "numeric" });
  };
  const since = (key: string | null) => {
    if (!key) return "starting today";
    const [y, m, d] = key.split("-").map(Number);
    return "since " + new Date(y, m - 1, d).toLocaleDateString(undefined, { month: "short", day: "numeric", year: "numeric" });
  };

  // screen-time chart scale (minutes)
  const axisMax = $derived(v ? niceMinutes(Math.max(...v.usage.map((d) => usageTotal(d) / 60))) : 30);
  const period = $derived(v ? v.usage.reduce((a, d) => ({ novel: a.novel + d.novel, manga: a.manga + d.manga, other: a.other + d.other }), { novel: 0, manga: 0, other: 0 }) : null);
  const avg = $derived(v && period ? (period.novel + period.manga + period.other) / v.usage.length : 0);
  // the calendar shows as many weeks as fit at a comfortable square size, a year at most
  const CELL = 20, GAP = 4, LABELS = 42 + 36; // day labels + the card's padding
  let calWidth = $state(0);
  const weeks = $derived(Math.max(MIN_WEEKS, Math.min(CAL_WEEKS_MAX, Math.floor((calWidth - LABELS + GAP) / (CELL + GAP)))));
  // phones can't fit MIN_WEEKS at full size: shrink the squares instead of running off the card
  const cell = $derived(calWidth ? Math.max(10, Math.min(CELL, Math.floor((calWidth - LABELS + GAP) / weeks - GAP))) : CELL);
  const cal = $derived(v ? calendar(v.counts, weeks, new Date()) : null);
  const calChapters = $derived(cal ? cal.weeks.flat().reduce((a, c) => a + c.count, 0) : 0);
  const periodLabel = $derived(weeks >= 52 ? "12 months" : `${Math.max(3, Math.round(weeks / 4.35))} months`);
  const maxOf = (rows: { v: number }[]) => Math.max(1, ...rows.map((r) => r.v));
</script>

<div class="screen">
  <header class="top-bar">
    <button class="icon-btn" title="Back" onclick={goBack}><Icon name="arrow_back" /></button>
    <h1>Statistics</h1>
  </header>

  <div class="scroll">
    {#if error}
      <p class="body-medium pad err">Couldn't load your statistics: {error}</p>
    {:else if !v}
      <div class="pad"><div class="spinner"></div></div>
    {:else}
      {@const lib = v.lib}
      <div class="content">
        <section>
          <h2 class="label-large">Your reading</h2>
          <div class="tiles six">
            <div class="tile"><span class="tl">Titles in library</span><span class="tv">{n(lib.novels + lib.manga)}</span><span class="ts">{n(lib.novels)} novels · {n(lib.manga)} manga</span></div>
            <div class="tile"><span class="tl">Chapters read</span><span class="tv">{n(lib.chaptersRead)}</span><span class="ts">in your library</span></div>
            <div class="tile"><span class="tl">Unread</span><span class="tv">{n(lib.unread)}</span><span class="ts">waiting for you</span></div>
            <div class="tile"><span class="tl">Finished</span><span class="tv">{n(lib.finished)}</span><span class="ts">series read to the end</span></div>
            <div class="tile"><span class="tl">Downloaded</span><span class="tv">{n(lib.downloaded)}</span><span class="ts">chapters on {device}</span></div>
            <div class="tile"><span class="tl">Bookmarked</span><span class="tv">{n(lib.bookmarked)}</span><span class="ts">chapters</span></div>
          </div>
        </section>

        <section class="st">
          <h2 class="label-large">Screen time</h2>
          <div class="tiles">
            <div class="tile"><span class="tl">Today</span><span class="tv">{duration(usageTotal(v.today))}</span><span class="ts">{duration(v.today.novel + v.today.manga)} of it reading</span></div>
            <div class="tile"><span class="tl">Daily average</span><span class="tv">{duration(avg)}</span><span class="ts">last {v.usage.length} days</span></div>
            <div class="tile"><span class="tl">All time</span><span class="tv">{duration(v.usageTotal)}</span><span class="ts">{since(v.usageSince)}</span></div>
          </div>

          <div class="card">
            <div class="ch">Today</div>
            {#if usageTotal(v.today) > 0}
              <div class="split" role="img" aria-label="Today's screen time split">
                {#if v.today.novel}<i class="c-novel" style:flex={v.today.novel} title="Reading novels: {duration(v.today.novel)}"></i>{/if}
                {#if v.today.manga}<i class="c-manga" style:flex={v.today.manga} title="Reading manga: {duration(v.today.manga)}"></i>{/if}
                {#if v.today.other}<i class="c-other" style:flex={v.today.other} title="Browsing & library: {duration(v.today.other)}"></i>{/if}
              </div>
            {:else}
              <p class="body-small muted">Nothing yet today. Time spent reading and browsing shows up here.</p>
            {/if}
            {#if usageTotal(v.today) > 0}
            <div class="keyrow">
              <span><i class="c-novel"></i>Reading novels <b>{duration(v.today.novel)}</b></span>
              <span><i class="c-manga"></i>Reading manga <b>{duration(v.today.manga)}</b></span>
              <span><i class="c-other"></i>Browsing &amp; library <b>{duration(v.today.other)}</b></span>
            </div>
            {/if}
          </div>

          <div class="card">
            <div class="ch">Last {v.usage.length} days</div>
            <div class="chart">
              <div class="yaxis"><span>{duration(axisMax * 60)}</span><span>{duration((axisMax / 2) * 60)}</span><span>0</span></div>
              <div class="plot">
                <div class="gridlines"><i></i><i></i><i></i></div>
                <div class="cols" style:--n={v.usage.length}>
                  {#each v.usage as d, i}
                    {@const tot = usageTotal(d)}
                    <div class="col" title="{shortDay(d.day)}: {duration(tot)}{tot ? ` (novels ${duration(d.novel)}, manga ${duration(d.manga)}, other ${duration(d.other)})` : ''}">
                      <div class="stack" style:height="{(tot / 60 / axisMax) * 100}%">
                        {#if d.other}<i class="c-other" style:flex={d.other}></i>{/if}
                        {#if d.manga}<i class="c-manga" style:flex={d.manga}></i>{/if}
                        {#if d.novel}<i class="c-novel" style:flex={d.novel}></i>{/if}
                      </div>
                      <span class="xl" class:today={i === v.usage.length - 1}>{#if i === v.usage.length - 1}<span class="wide">Today</span><span class="narrow">{Number(d.day.slice(8))}</span>{:else}{Number(d.day.slice(8))}{/if}</span>
                    </div>
                  {/each}
                </div>
              </div>
            </div>
            {#if period}
              <div class="keyrow">
                <span><i class="c-novel"></i>Novels <b>{duration(period.novel)}</b></span>
                <span><i class="c-manga"></i>Manga <b>{duration(period.manga)}</b></span>
                <span><i class="c-other"></i>Browsing &amp; library <b>{duration(period.other)}</b></span>
              </div>
            {/if}
            <p class="body-small muted note">Counted while Kizuna is in front and in use, and only on {device}. Incognito pauses it.</p>
          </div>
        </section>

        <section>
          <h2 class="label-large">Activity · last {periodLabel}</h2>
          <div class="card" bind:clientWidth={calWidth}>
            {#if cal}
            <div class="cal" style:--weeks={weeks} style:--cell="{cell}px">
              <div class="months">{#each cal.months as m}<span style:grid-column={m.col + 1}>{m.label}</span>{/each}</div>
              <div class="wd"><span></span><span>Mon</span><span></span><span>Wed</span><span></span><span>Fri</span><span></span></div>
              <div class="heat">
                {#each cal.weeks as week, w}
                  {#each week as c, d}
                    <i class="l{c.future ? 'f' : level(c.count)}" style:grid-column={w + 1} style:grid-row={d + 1}
                      title={c.future ? "" : `${c.date.toLocaleDateString(undefined, { weekday: "short", month: "short", day: "numeric" })}: ${c.count} chapter${c.count === 1 ? "" : "s"}`}></i>
                  {/each}
                {/each}
              </div>
            </div>
            {/if}
            <div class="under">
              <span class="body-small muted">{isMobile ? "Each square is a day; darker means more chapters read." : "Each square is a day; hover one to see how many chapters you read."}</span>
              <span class="legend">Less <i class="l0"></i><i class="l1"></i><i class="l2"></i><i class="l3"></i><i class="l4"></i> More</span>
            </div>
            <div class="facts">
              <div><span class="fv">{v.streak.current} {v.streak.current === 1 ? "day" : "days"}</span><span class="fl">current streak</span></div>
              <div><span class="fv">{v.streak.best} {v.streak.best === 1 ? "day" : "days"}</span><span class="fl">best streak</span></div>
              <div><span class="fv">{v.daysThisMonth} of {v.daysInMonthSoFar}</span><span class="fl">days read this month</span></div>
              <div><span class="fv">{n(calChapters)}</span><span class="fl">chapters in {periodLabel}</span></div>
              <div><span class="fv">{v.busiest ?? "—"}</span><span class="fl">your most active day</span></div>
            </div>
          </div>
        </section>

        <section>
          <h2 class="label-large">Favourites</h2>
          <div class="three">
            {#each [
              { title: "Most read", rows: lib.topTitles.map((t) => ({ label: t.title, v: t.read, href: `/novel/${t.id}`, unit: "chapters read" })), empty: "Read a few chapters to see your favourites." },
              { title: "Top genres", rows: lib.topGenres.map((g) => ({ label: g.name, v: g.titles, href: "", unit: "titles" })), empty: "Genres appear once your library has titles." },
              { title: "Top sources", rows: lib.topSources.map((s) => ({ label: v!.sourceName(s.sourceId), v: s.titles, href: "", unit: "titles" })), empty: "Sources appear once your library has titles." },
            ] as list}
              {@const max = maxOf(list.rows)}
              <div class="card">
                <div class="ch">{list.title}</div>
                {#each list.rows as r}
                  <svelte:element this={r.href ? "a" : "div"} href={r.href || undefined} class="bar" title="{r.label}: {r.v} {r.unit}">
                    <span class="bl">{r.label}</span>
                    <span class="track"><span class="fill" style:width="{(r.v / max) * 100}%"></span></span>
                    <span class="bv">{n(r.v)}</span>
                  </svelte:element>
                {:else}
                  <p class="body-small muted">{list.empty}</p>
                {/each}
              </div>
            {/each}
          </div>
        </section>
      </div>
    {/if}
  </div>
</div>

<style>
  .content { padding: 0 24px 32px; }
  .pad { padding: 24px; }
  .err { color: var(--error); }
  section { margin-bottom: 26px; }
  h2 { color: var(--primary); margin: 12px 0 10px; }
  .tiles { display: grid; grid-template-columns: repeat(auto-fit, minmax(190px, 1fr)); gap: 10px; }
  /* six tiles: an even 3 x 2 (or 2 x 3), never 5 + a lone one */
  .tiles.six { grid-template-columns: repeat(3, minmax(0, 1fr)); }
  @media (min-width: 1400px) { .tiles.six { grid-template-columns: repeat(6, minmax(0, 1fr)); } }
  @media (max-width: 760px) { .tiles.six { grid-template-columns: repeat(2, minmax(0, 1fr)); } }
  .tile, .card { border-radius: var(--radius-l); background: var(--surface-container-low); }
  .tile { display: flex; flex-direction: column; padding: 14px 16px; }
  .tl, .ts, .fl { font-size: 12px; color: var(--on-surface-variant); }
  .tv { font-size: 28px; font-weight: 600; line-height: 1.25; margin: 2px 0; }
  .card { padding: 16px 18px; margin-top: 10px; }
  .ch { font-size: 13px; font-weight: 600; margin-bottom: 8px; }
  .note { margin: 10px 0 0; }

  /* screen-time categories: validated palette (CVD-safe), light and dark steps */
  .st { --c-novel: #338ced; --c-manga: #e76624; --c-other: #00a888; }
  :global(:root[data-dark="false"]) .st { --c-novel: #257de0; --c-manga: #f47230; --c-other: #00b894; }
  .c-novel { background: var(--c-novel); }
  .c-manga { background: var(--c-manga); }
  .c-other { background: var(--c-other); }
  .split { display: flex; gap: 2px; height: 14px; border-radius: 7px; overflow: hidden; margin: 4px 0 12px; }
  .split i { display: block; min-width: 4px; }
  .keyrow { display: flex; flex-wrap: wrap; gap: 6px 18px; font-size: 12px; color: var(--on-surface-variant); }
  .keyrow i { display: inline-block; width: 10px; height: 10px; border-radius: 3px; margin-right: 6px; vertical-align: -1px; }
  .keyrow b { color: var(--on-surface); font-weight: 600; margin-left: 4px; }
  .chart { display: grid; grid-template-columns: 52px 1fr; gap: 8px; margin: 4px 0 12px; }
  .yaxis { display: flex; flex-direction: column; justify-content: space-between; height: 160px; font-size: 11px; color: var(--on-surface-variant); text-align: right; transform: translateY(-6px); }
  .plot { position: relative; }
  .gridlines { position: absolute; inset: 0 0 22px 0; display: flex; flex-direction: column; justify-content: space-between; pointer-events: none; }
  .gridlines i { display: block; border-top: 1px solid var(--outline-variant); opacity: 0.5; }
  .cols { position: relative; display: grid; grid-template-columns: repeat(var(--n), minmax(0, 1fr)); gap: 6px; height: 182px; align-items: end; }
  .col { display: flex; flex-direction: column; align-items: center; justify-content: flex-end; gap: 6px; height: 100%; }
  .stack { display: flex; flex-direction: column; gap: 2px; width: min(24px, 70%); min-height: 0; max-height: 160px; border-radius: 4px 4px 0 0; overflow: hidden; }
  .stack i { display: block; min-height: 2px; }
  .xl { font-size: 11px; color: var(--on-surface-variant); height: 16px; }
  .xl.today { color: var(--on-surface); font-weight: 600; }
  .xl .narrow { display: none; }
  /* phones: 14 columns need tighter spacing, and "Today" would run into its neighbours */
  @media (max-width: 600px) {
    .content { padding: 0 16px 32px; }
    .chart { grid-template-columns: 40px 1fr; gap: 6px; }
    .cols { gap: 3px; }
    .xl .wide { display: none; }
    .xl .narrow { display: inline; }
  }

  /* activity calendar: one hue, light to dark */
  .cal { display: grid; grid-template-columns: 34px auto; justify-content: start; gap: 6px 8px; }
  .months { grid-column: 2; display: grid; grid-template-columns: repeat(var(--weeks), var(--cell)); gap: 4px; white-space: nowrap; font-size: 11px; color: var(--on-surface-variant); }
  .wd { display: grid; grid-template-rows: repeat(7, var(--cell)); gap: 4px; font-size: 11px; color: var(--on-surface-variant); align-items: center; }
  .heat { display: grid; grid-template-columns: repeat(var(--weeks), var(--cell)); grid-template-rows: repeat(7, var(--cell)); gap: 4px; }
  .heat i, .legend i { border-radius: 4px; background: var(--surface-container-highest); }
  .l1 { background: color-mix(in srgb, var(--primary) 30%, var(--surface-container-highest)) !important; }
  .l2 { background: color-mix(in srgb, var(--primary) 55%, var(--surface-container-highest)) !important; }
  .l3 { background: color-mix(in srgb, var(--primary) 78%, var(--surface-container-highest)) !important; }
  .l4 { background: var(--primary) !important; }
  .lf { background: transparent !important; }
  .under { display: flex; justify-content: space-between; align-items: center; gap: 12px; margin-top: 10px; flex-wrap: wrap; }
  .legend { display: inline-flex; align-items: center; gap: 4px; font-size: 11px; color: var(--on-surface-variant); }
  .legend i { display: inline-block; width: 12px; height: 12px; border-radius: 3px; }
  .facts { display: grid; grid-template-columns: repeat(auto-fit, minmax(140px, 1fr)); gap: 12px; margin-top: 16px; padding-top: 14px; border-top: 1px solid var(--outline-variant); }
  .facts > div { display: flex; flex-direction: column; }
  .fv { font-size: 20px; font-weight: 600; }

  /* top lists */
  .three { display: grid; grid-template-columns: repeat(auto-fit, minmax(240px, 1fr)); gap: 10px; }
  .three .card { margin-top: 0; }
  .bar { display: grid; grid-template-columns: minmax(0, 1.1fr) 1fr 40px; gap: 10px; align-items: center; margin: 4px -6px; padding: 4px 6px; border-radius: 8px; font-size: 13px; color: inherit; text-decoration: none; }
  a.bar:hover { background: color-mix(in srgb, var(--on-surface) 6%, transparent); }
  .bl { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--on-surface); }
  .track { height: 8px; border-radius: 4px; background: var(--surface-container-highest); }
  .fill { display: block; height: 100%; min-width: 4px; border-radius: 4px; background: var(--primary); }
  .bv { text-align: right; color: var(--on-surface-variant); }
</style>
