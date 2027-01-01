<script module lang="ts">
  const shapes = {
    manga: "M4 5.5A1.5 1.5 0 0 1 5.500 4H12v16H5.500A1.500 1.500 0 0 1 4 18.500zM12 4h6.500A1.500 1.500 0 0 1 20 5.500v13a1.500 1.500 0 0 1-1.500 1.500H12M4 11h8M15 8.500h2M15 12h2",
    comics: "M12.500 2.800l1.700 4.400 4.300-2.200-.8 4.700 4.300 1.400-3.800 2.500 2.200 4.300-4.700-.7-1.200 4.300-3-3.700-4.100 2.600.5-4.700-4.600-1.100 4-2.700L5 7.700l4.700.3z",
    books: "M5 4h3v16H5zM10 4h3v16h-3zM15.300 5.200l2.900-.8 3.600 14.800-2.900.8z",
    browse: "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM3 12h18M12 3c2.500 2.700 3.800 5.700 3.800 9s-1.300 6.300-3.800 9c-2.500-2.700-3.800-5.700-3.800-9S9.500 5.700 12 3z",
    updates: "M6 9a6 6 0 1 1 12 0c0 5 2 6.500 2 6.500H4S6 14 6 9zM10 19.500a2.200 2.200 0 0 0 4 0",
    history: "M12 21a9 9 0 1 0-8.500-6M3 20v-5h5M12 7v5l3.500 2",
    downloads: "M12 4v11M7.500 11 12 15.500 16.500 11M5 20h14",
    settings: "M4 7h9M17 7h3M4 17h3M11 17h9M15 9.500a2.500 2.500 0 1 0 0-5 2.500 2.500 0 0 0 0 5zM9 19.500a2.500 2.500 0 1 0 0-5 2.500 2.500 0 0 0 0 5z",
    back: "M15 5l-7 7 7 7",
    forward: "M9 5l7 7-7 7",
    close: "M6 6l12 12M18 6 6 18",
    plus: "M12 5v14M5 12h14",
    search: "M11 18a7 7 0 1 0 0-14 7 7 0 0 0 0 14zM16.200 16.200 21 21",
    zoom: "M11 18a7 7 0 1 0 0-14 7 7 0 0 0 0 14zM16.200 16.200 21 21M11 8v6M8 11h6",
    check: "M5 12.500l4.500 4.500L19 7.500",
    more: "M12 6h.01M12 12h.01M12 18h.01",
    refresh: "M20 5v5h-5M4 19v-5h5M19 10a7.500 7.500 0 0 0-13.300-2M5 14a7.500 7.500 0 0 0 13.300 2",
    trash: "M4 7h16M9 7V4h6v3M6.500 7l1 13h9l1-13M10 11v5M14 11v5",
    bookmark: "M7 4h10v16l-5-4-5 4z",
    list: "M9 6h11M9 12h11M9 18h11M4.500 6h.01M4.500 12h.01M4.500 18h.01",
    text: "M4 18 9 6l5 12M5.700 14h6.600M15.500 18l3-7 3 7M16.400 16h4.200",
    full: "M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5",
    folder: "M3.500 6.500a1 1 0 0 1 1-1H9l2 2.500h8.500a1 1 0 0 1 1 1V18a1 1 0 0 1-1 1h-15a1 1 0 0 1-1-1z",
    edit: "M5 19l1-4L16.500 4.500l3 3L9 18z",
    shelf: "M4 20h16M6 20V8h3v12M11 20V5h3v15M16.500 20V10h2.500v10",
    anilist: "M12 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM4.500 20.500c.600-4 3.500-6 7.500-6s6.900 2 7.500 6",
    outside: "M14 4h6v6M20 4l-9 9M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5",
    play: "M8 5l11 7-11 7z",
    pause: "M9 5v14M15 5v14",
    puzzle: "M10 4.500a2 2 0 1 1 4 0V6h4v4h1.500a2 2 0 1 1 0 4H18v5h-5v-1.500a2 2 0 1 0-4 0V19H5v-5h1.500a2 2 0 1 0 0-4H5V6h5z",
  };
  export type IconName = keyof typeof shapes;
</script>

<script lang="ts">
  let { name, size = 18, flips = false, fill = false }: { name: IconName; size?: number; flips?: boolean; fill?: boolean } = $props();
</script>

<svg class={[flips && "flips"]} width={size} height={size} viewBox="0 0 24 24" fill={fill ? "currentColor" : "none"} stroke="currentColor" stroke-width="1.700" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
  <path d={shapes[name]} />
</svg>

<style>
  svg {
    flex: none;
  }
</style>
