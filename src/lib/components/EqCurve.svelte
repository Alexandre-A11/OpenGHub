<script lang="ts">
  /**
   * An equalizer drawn as its curve: one handle per band, dragged up and down
   * (or moved with the arrow keys once focused), with the smooth response
   * through them. Replaces a stack of sliders with the picture people know
   * from audio apps.
   */
  interface Props {
    /** Band centres in Hz, low to high. */
    bands: number[];
    /** Gain per band in dB; changed in place. */
    gains: number[];
    /** Largest boost or cut, in dB. */
    max: number;
    step?: number;
    disabled?: boolean;
    /** Called after every change of a gain. */
    oninput?: () => void;
  }
  let { bands, gains = $bindable(), max, step = 0.5, disabled = false, oninput }: Props = $props();

  const W = 640;
  const H = 260;
  const PAD_X = 34;
  const PAD_TOP = 26;
  const PAD_BOTTOM = 34;
  const plotH = H - PAD_TOP - PAD_BOTTOM;

  let svg = $state<SVGSVGElement | null>(null);
  let dragging = $state<number | null>(null);
  let focused = $state<number | null>(null);

  const x = (i: number) => PAD_X + (i * (W - 2 * PAD_X)) / Math.max(1, bands.length - 1);
  const y = (db: number) => PAD_TOP + plotH / 2 - (db / max) * (plotH / 2);
  const label = (hz: number) => (hz >= 1000 ? `${hz / 1000}k` : `${hz}`);
  const db = (v: number) => `${v > 0 ? "+" : ""}${v.toFixed(1)} dB`;

  /** A Catmull-Rom spline through the handles, as cubic Bézier segments. */
  const curve = $derived.by(() => {
    const pts = gains.map((g, i) => [x(i), y(g)] as const);
    if (pts.length < 2) return "";
    let d = `M${pts[0][0]},${pts[0][1]}`;
    for (let i = 0; i < pts.length - 1; i++) {
      const p0 = pts[Math.max(0, i - 1)];
      const p1 = pts[i];
      const p2 = pts[i + 1];
      const p3 = pts[Math.min(pts.length - 1, i + 2)];
      const c1 = [p1[0] + (p2[0] - p0[0]) / 6, p1[1] + (p2[1] - p0[1]) / 6];
      const c2 = [p2[0] - (p3[0] - p1[0]) / 6, p2[1] - (p3[1] - p1[1]) / 6];
      d += ` C${c1[0]},${c1[1]} ${c2[0]},${c2[1]} ${p2[0]},${p2[1]}`;
    }
    return d;
  });
  const area = $derived(curve ? `${curve} L${x(bands.length - 1)},${y(0)} L${x(0)},${y(0)} Z` : "");

  function set(i: number, value: number) {
    const v = Math.max(-max, Math.min(max, Math.round(value / step) * step));
    if (v === gains[i]) return;
    gains[i] = v;
    oninput?.();
  }

  function fromPointer(e: PointerEvent): number {
    const r = svg!.getBoundingClientRect();
    const py = ((e.clientY - r.top) / r.height) * H;
    return ((PAD_TOP + plotH / 2 - py) / (plotH / 2)) * max;
  }

  function down(i: number, e: PointerEvent) {
    if (disabled) return;
    e.preventDefault();
    (e.currentTarget as Element).setPointerCapture(e.pointerId);
    dragging = i;
    (e.currentTarget as SVGElement).focus();
  }

  function move(i: number, e: PointerEvent) {
    if (dragging === i) set(i, fromPointer(e));
  }

  function key(i: number, e: KeyboardEvent) {
    if (disabled) return;
    const moves: Record<string, number> = { ArrowUp: step, ArrowDown: -step, PageUp: 3, PageDown: -3 };
    if (e.key in moves) set(i, gains[i] + moves[e.key]);
    else if (e.key === "Home") set(i, 0);
    else if (e.key === "ArrowRight" || e.key === "ArrowLeft") {
      const next = i + (e.key === "ArrowRight" ? 1 : -1);
      const el = svg?.querySelectorAll<SVGElement>(".handle")[next];
      el?.focus();
    } else return;
    e.preventDefault();
  }
</script>

<svg bind:this={svg} class="eq" class:disabled viewBox="0 0 {W} {H}" role="group" aria-label="Equalizer curve">
  {#each [max, max / 2, 0, -max / 2, -max] as g (g)}
    <line class="grid" class:zero={g === 0} x1={PAD_X} x2={W - PAD_X} y1={y(g)} y2={y(g)} />
    <text class="scale" x={PAD_X - 8} y={y(g) + 4} text-anchor="end">{g > 0 ? "+" : ""}{g}</text>
  {/each}
  {#each bands as hz, i (hz)}
    <line class="grid" x1={x(i)} x2={x(i)} y1={PAD_TOP} y2={H - PAD_BOTTOM} />
    <text class="band" x={x(i)} y={H - 12} text-anchor="middle">{label(hz)}</text>
  {/each}

  <path class="area" d={area} />
  <path class="line" d={curve} />

  {#each gains as g, i (i)}
    {@const active = dragging === i || focused === i}
    {#if active}
      <text class="value" x={x(i)} y={y(g) - 14} text-anchor="middle">{db(g)}</text>
    {/if}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <g
      class="handle"
      class:active
      role="slider"
      tabindex={disabled ? -1 : 0}
      aria-label="{label(bands[i])} Hz"
      aria-valuemin={-max}
      aria-valuemax={max}
      aria-valuenow={g}
      aria-valuetext={db(g)}
      onpointerdown={(e) => down(i, e)}
      onpointermove={(e) => move(i, e)}
      onpointerup={() => (dragging = null)}
      onpointercancel={() => (dragging = null)}
      onkeydown={(e) => key(i, e)}
      onfocus={() => (focused = i)}
      onblur={() => (focused = null)}
    >
      <circle class="hit" cx={x(i)} cy={y(g)} r="18" />
      <circle class="dot" cx={x(i)} cy={y(g)} r={active ? 8 : 6.5} />
    </g>
  {/each}
</svg>

<style>
  .eq {
    width: 100%;
    max-width: 760px;
    height: auto;
    overflow: visible;
    touch-action: none;
    user-select: none;
  }

  .grid {
    stroke: var(--line);
    stroke-width: 1;
  }

  .grid.zero {
    stroke: var(--line-strong);
  }

  .scale,
  .band {
    fill: var(--text-dimmer);
    font-size: 11px;
    font-variant-numeric: tabular-nums;
  }

  .band {
    font-size: 12px;
  }

  .area {
    fill: var(--accent);
    opacity: 0.14;
  }

  .line {
    fill: none;
    stroke: var(--accent);
    stroke-width: 2.5;
    stroke-linejoin: round;
  }

  .handle {
    cursor: ns-resize;
    outline: none;
  }

  .hit {
    fill: transparent;
  }

  .dot {
    fill: var(--bg, #0b0b0d);
    stroke: var(--accent);
    stroke-width: 2.5;
    transition: r 120ms var(--ease);
  }

  .handle.active .dot,
  .handle:hover .dot {
    fill: var(--accent);
  }

  .handle:focus-visible .dot {
    stroke: var(--text);
    stroke-width: 3;
  }

  .value {
    fill: var(--text);
    font-size: 12px;
    font-weight: 700;
    font-variant-numeric: tabular-nums;
  }

  .disabled .line,
  .disabled .dot {
    stroke: var(--text-dimmer);
  }

  .disabled .area {
    fill: var(--text-dimmer);
  }

  .disabled .handle {
    cursor: default;
  }
</style>
