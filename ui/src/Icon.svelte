<script module>
  // 16x16, 1.4 stroke, drawn for this app.
  const P = {
    all: 'M2.5 4.5h11M2.5 8h11M2.5 11.5h11',
    running: 'M8 2.5v7.5M4.8 7.2 8 10.4l3.2-3.2M3 13.5h10',
    paused: 'M6 4v8M10 4v8',
    done: 'M8 14A6 6 0 1 0 8 2a6 6 0 0 0 0 12ZM5.4 8.2l1.8 1.8 3.4-3.7',
    Video: 'M2 4.5h8.5v7H2zM10.5 7l3.5-2v6l-3.5-2',
    Music: 'M6 12V3.5l7-1.2v8.2M6 12a2 1.6 0 1 1-4 0 2 1.6 0 0 1 4 0ZM13 10.5a2 1.6 0 1 1-4 0 2 1.6 0 0 1 4 0Z',
    Archives: 'M2.5 5.5v8h11v-8M1.8 2.5h12.4v3H1.8zM6.3 8.3h3.4',
    Programs: 'M2.5 3h11v10h-11zM2.5 5.8h11M4.5 4.4h.01M6.3 4.4h.01',
    Documents: 'M4 1.8h5.2L12.5 5v9.2H4zM9 2v3.3h3.3M6 8.2h4.5M6 10.8h4.5',
    Images: 'M2 3h12v10H2zM2 11l3.3-3.4 2.6 2.4 2.4-2 3.7 3.2M5.5 6h.01',
    Other: 'M4 1.8h5.2L12.5 5v9.2H4zM9 2v3.3h3.3',
    settings: 'M2.5 4.5h6M12 4.5h1.5M8.5 4.5a1.75 1.75 0 1 0 3.5 0 1.75 1.75 0 0 0-3.5 0ZM2.5 11.5H4M7.5 11.5h6M4 11.5a1.75 1.75 0 1 0 3.5 0 1.75 1.75 0 0 0-3.5 0Z',
    plus: 'M8 3v10M3 8h10',
    pause: 'M5.8 3.5v9M10.2 3.5v9',
    play: 'M5 3.2v9.6L12.5 8z',
    trash: 'M2.8 4.2h10.4M6.2 4V2.6h3.6V4M4 4.2l.6 9.2h6.8l.6-9.2M6.7 6.8v4M9.3 6.8v4',
    info: 'M8 14A6 6 0 1 0 8 2a6 6 0 0 0 0 12ZM8 7.3v3.6M8 5.1h.01',
    search: 'M7 11.5a4.5 4.5 0 1 0 0-9 4.5 4.5 0 0 0 0 9ZM10.4 10.4l3.1 3.1',
    folder: 'M1.8 4v8.5h12.4V5.3H7.6L6.2 3.6H1.8z',
    retry: 'M12.8 8a4.8 4.8 0 1 1-1.5-3.5M11.8 1.8v3H8.8',
    link: 'M6.8 9.2a2.6 2.6 0 0 0 3.7 0l2.1-2.1a2.6 2.6 0 0 0-3.7-3.7l-1 1M9.2 6.8a2.6 2.6 0 0 0-3.7 0L3.4 8.9a2.6 2.6 0 0 0 3.7 3.7l1-1',
    down: 'M8 3v10M3.8 8.8 8 13l4.2-4.2',
    min: 'M3 8h10',
    max: 'M3.5 3.5h9v9h-9z',
    x: 'm3.5 3.5 9 9m0-9-9 9',
    warn: 'M8 2.2 14.2 13H1.8zM8 6.3v3.2M8 11.3h.01',
  };
</script>

<script>
  let { name, size = 16 } = $props();
</script>

<svg width={size} height={size} viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d={P[name] ?? P.Other} /></svg>
