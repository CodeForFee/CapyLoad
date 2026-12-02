<script>
  // Alive only while someone is looking: no frames are drawn for a window in the background.
  let awake = $state(document.hasFocus());
</script>

<svelte:window onfocus={() => (awake = true)} onblur={() => (awake = false)} />

<!-- A capybara in warm water with a yuzu on its head. It draws itself once, then just floats. -->
<svg class="capy" class:asleep={!awake} viewBox="0 0 200 130" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
  <defs>
    <linearGradient id="capy-fade"><stop offset="0" stop-color="#000" /><stop offset="0.14" stop-color="#fff" /><stop offset="0.86" stop-color="#fff" /><stop offset="1" stop-color="#000" /></linearGradient>
    <mask id="capy-mask"><rect x="0" y="84" width="200" height="46" fill="url(#capy-fade)" stroke="none" /></mask>
  </defs>
  <g class="float">
    <path class="draw" pathLength="1" d="M40 100c-4-36 18-58 52-58 12 0 21 2 30 6 5-7 13-8 15-3 1 4-1 7-3 9 12 4 22 11 24 22 2 12-6 20-18 21h-14c-3 0-5 1-7 1" />
    <ellipse class="eye" cx="127" cy="64" rx="2.1" ry="2.1" />
    <path class="draw late" pathLength="1" d="M150 74c3-1 6 0 7 2M141 86c5 2 10 1 13-2" />
    <g class="fruit">
      <circle class="yuzu" cx="104" cy="29" r="11" />
      <path class="draw last" pathLength="1" d="M104 18c1-5 5-7 9-7-1 5-4 7-9 7Z" />
    </g>
  </g>
  <!-- Each wave is one period wider than the picture, so sliding by a period never shows a seam. -->
  <g class="sea" mask="url(#capy-mask)">
    <path class="wave" d="M-56 101c10-5 18-5 28 0s18 5 28 0 18-5 28 0 18 5 28 0 18-5 28 0 18 5 28 0 18-5 28 0 18 5 28 0 18-5 28 0 18 5 28 0" />
    <path class="wave two" d="M-50 115c9-4 16-4 25 0s16 4 25 0 16-4 25 0 16 4 25 0 16-4 25 0 16 4 25 0 16-4 25 0 16 4 25 0 16-4 25 0 16 4 25 0" />
  </g>
</svg>

<style>
  .capy { width: 210px; color: var(--text); overflow: visible; }
  .draw { stroke-dasharray: 1; animation: draw 1.1s ease-out both; }
  .late { animation-delay: 0.7s; }
  .last { animation-delay: 1.3s; }
  .float { animation: bob 3.4s 1.2s ease-in-out infinite; transform-origin: 96px 100px; }
  .eye { fill: currentColor; stroke: none; transform-origin: 127px 64px; animation: blink 4.6s 2s infinite both; }
  .fruit { animation: rock 3.4s 1.5s ease-in-out infinite; transform-origin: 104px 41px; }
  .yuzu { fill: var(--accent); stroke: none; animation: drop 0.55s 0.95s cubic-bezier(0.3, 1.5, 0.5, 1) both; }
  .sea { color: var(--accent); animation: rise 0.8s 0.3s ease-out both; }
  .wave { animation: drift 4.2s linear infinite; }
  .two { opacity: 0.5; animation: drift2 5.6s linear infinite reverse; }
  .asleep .float, .asleep .eye, .asleep .fruit, .asleep .wave { animation-play-state: paused; }
  @keyframes draw { from { stroke-dashoffset: 1; } }
  @keyframes drop { from { opacity: 0; translate: 0 -22px; } }
  @keyframes rise { from { opacity: 0; translate: 0 8px; } }
  @keyframes bob { 50% { transform: translateY(3.2px) rotate(-1.1deg); } }
  @keyframes rock { 50% { transform: rotate(4.5deg); } }
  @keyframes blink { 0%, 93%, 100% { transform: scaleY(1); } 96% { transform: scaleY(0.1); } }
  @keyframes drift { to { transform: translateX(56px); } }
  @keyframes drift2 { to { transform: translateX(50px); } }
</style>
