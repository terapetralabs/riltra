<!-- SPDX-License-Identifier: Apache-2.0 -->
<script lang="ts">
  // Decoration only: the button around it carries the name and the tooltip.
  const paths = {
    overview: "M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z",
    changes: "M12 3v10M7 8h10M7 19h10",
    code: "M9 7l-5 5 5 5M15 7l5 5-5 5",
    knowledge: "M5 4h14v16H7a2 2 0 0 1-2-2zM5 18a2 2 0 0 1 2-2h12M9 8h6",
    vault: "M3 5h18v4H3zM5 9v10h14V9M10 13h4",
    search: "M11 5a6 6 0 1 0 0 12 6 6 0 0 0 0-12zM15.5 15.5L20 20",
    settings: "M4 7h9M17 7h3M4 17h3M11 17h9M13 5h4v4h-4zM7 15h4v4H7z",
    minimize: "M6 12h12",
    maximize: "M6 6h12v12H6z",
    close: "M6 6l12 12M18 6L6 18",
    "panel-left": "M3 5h18v14H3zM9 5v14",
    "panel-right": "M3 5h18v14H3zM15 5v14",
  };
  let { name }: { name: keyof typeof paths } = $props();
</script>

<svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.6"
  stroke-linejoin="round" stroke-linecap="round" aria-hidden="true" focusable="false"><path d={paths[name]} /></svg>
