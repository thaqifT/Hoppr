<script lang="ts">
  /**
   * One stroke weight, one grid, one set of caps. Every glyph is drawn on a
   * 24px box with 1.5px strokes so a 13px icon and a 16px icon read as the
   * same drawing at different sizes €” which is the whole trick to not looking
   * like a pile of borrowed SVGs.
   */
  type Name =
    | "hop"
    | "doctor"
    | "send"
    | "copy"
    | "check"
    | "refresh"
    | "pause"
    | "play"
    | "folder"
    | "search"
    | "external"
    | "power"
    | "warn"
    | "cross"
    | "dash"
    | "bolt";

  let { name, size = 14 }: { name: Name; size?: number } = $props();
</script>

<svg
  viewBox="0 0 24 24"
  width={size}
  height={size}
  fill="none"
  stroke="currentColor"
  stroke-width="1.5"
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"
  focusable="false"
>
  {#if name === "hop"}
    <!-- A hare's arc: the actual hop, not a lightning bolt. -->
    <path d="M4 16c3.4-1 5.8-3.2 7-6.4" />
    <circle cx="16.4" cy="7.6" r="2.4" />
    <path d="M6.5 19.5h11" />
  {:else if name === "bolt"}
    <path d="M13 3 5.5 13.5H11l-1 7.5 7.5-10.5H12z" />
  {:else if name === "doctor"}
    <!-- Clipboard with a pulse: a check that reads the machine. -->
    <path d="M8 4h8v2.5H8z" />
    <path d="M16 4h2.5A1.5 1.5 0 0 1 20 5.5v14A1.5 1.5 0 0 1 18.5 21h-13A1.5 1.5 0 0 1 4 19.5v-14A1.5 1.5 0 0 1 5.5 4H8" />
    <path d="M7 12.5h2.2l1.6-2.4 2 5 1.5-2.6H17" />
  {:else if name === "send"}
    <path d="M20.5 3.5 3.5 10l6.8 2.7L13 20.5z" />
    <path d="M20.5 3.5 10.3 12.7" />
  {:else if name === "copy"}
    <rect x="9" y="9" width="11" height="11" rx="1.6" />
    <path d="M15 9V5.6A1.6 1.6 0 0 0 13.4 4H5.6A1.6 1.6 0 0 0 4 5.6v7.8A1.6 1.6 0 0 0 5.6 15H9" />
  {:else if name === "check"}
    <path d="M4.5 12.5 9.5 17.5 19.5 6.5" />
  {:else if name === "refresh"}
    <path d="M20 11a8 8 0 1 0-.7 4" />
    <path d="M20 5.5V11h-5.5" />
  {:else if name === "pause"}
    <path d="M9 5.5v13M15 5.5v13" />
  {:else if name === "play"}
    <path d="M7.5 4.8 19 12 7.5 19.2z" />
  {:else if name === "folder"}
    <path d="M3.5 7.2A1.7 1.7 0 0 1 5.2 5.5h3.6l1.8 2.2h8.2a1.7 1.7 0 0 1 1.7 1.7v8.4a1.7 1.7 0 0 1-1.7 1.7H5.2a1.7 1.7 0 0 1-1.7-1.7z" />
  {:else if name === "search"}
    <circle cx="10.8" cy="10.8" r="6.3" />
    <path d="m15.4 15.4 4.1 4.1" />
  {:else if name === "external"}
    <path d="M14 4h6v6" />
    <path d="M20 4 11 13" />
    <path d="M18 14.5v4A1.5 1.5 0 0 1 16.5 20h-11A1.5 1.5 0 0 1 4 18.5v-11A1.5 1.5 0 0 1 5.5 6h4" />
  {:else if name === "power"}
    <path d="M12 3.5v8" />
    <path d="M17.6 6.6a7.5 7.5 0 1 1-11.2 0" />
  {:else if name === "warn"}
    <path d="M12 4.2 21 20H3z" />
    <path d="M12 10v4.4" />
    <circle cx="12" cy="17.2" r="0.9" fill="currentColor" stroke="none" />
  {:else if name === "cross"}
    <path d="M6 6l12 12M18 6L6 18" />
  {:else if name === "dash"}
    <path d="M5 12h14" />
  {/if}
</svg>

<style>
  svg {
    display: block;
    flex: 0 0 auto;
  }
</style>
