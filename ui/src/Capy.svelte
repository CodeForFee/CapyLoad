<!-- The one illustration: a capybara in the water with a yuzu on its head. Drawn once, then still. -->
<svg class="capy" viewBox="0 0 200 130" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
  <path class="body" pathLength="1" d="M40 98c-4-34 18-56 52-56 12 0 21 2 30 6 5-7 13-8 15-3 1 4-1 7-3 9 12 4 22 11 24 22 2 12-6 20-18 21h-14c-3 0-5 1-7 1" />
  <path class="face" pathLength="1" d="M127 64h.01M150 74c3-1 6 0 7 2M141 86c5 2 10 1 13-2" />
  <circle class="yuzu" cx="104" cy="29" r="11" />
  <path class="leaf" pathLength="1" d="M104 18c1-5 5-7 9-7-1 5-4 7-9 7Z" />
  <path class="water" pathLength="1" d="M8 100c10-5 18-5 28 0s18 5 28 0 18-5 28 0 18 5 28 0 18-5 28 0 18 5 28 0 10-4 16-4" />
  <path class="water two" pathLength="1" d="M34 114c9-4 16-4 25 0s16 4 25 0 16-4 25 0 16 4 25 0 16-4 25 0" />
</svg>

<style>
  .capy { width: 190px; color: var(--text); opacity: 0.85; }
  path { stroke-dasharray: 1; animation: draw 1.1s ease-out both; }
  .face { animation-delay: 0.7s; }
  .water { color: var(--accent); stroke: currentColor; animation-delay: 0.35s; }
  .two { opacity: 0.5; animation-delay: 0.55s; }
  .yuzu { fill: var(--accent); stroke: none; animation: drop 0.55s 0.95s cubic-bezier(0.3, 1.5, 0.5, 1) both; }
  .leaf { animation-delay: 1.3s; }
  @keyframes draw { from { stroke-dashoffset: 1; } }
  @keyframes drop { from { opacity: 0; translate: 0 -22px; } }
</style>
