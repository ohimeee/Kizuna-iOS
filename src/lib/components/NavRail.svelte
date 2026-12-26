<script lang="ts">
  import { page } from "$app/state";
  import Icon from "./Icon.svelte";
  import { updatesBadge } from "$lib/updatesBadge.svelte";
  import { settings } from "$lib/settings.svelte";

  // Same destinations and order as the Android bottom bar.
  const items = [
    { href: "/library", label: "Library", icon: "local_library" },
    { href: "/updates", label: "Updates", icon: "release_alert" },
    { href: "/history", label: "History", icon: "history" },
    { href: "/browse", label: "Browse", icon: "explore" },
    { href: "/more", label: "More", icon: "more_horiz" },
  ];

  const active = (href: string) => page.url.pathname === href || page.url.pathname.startsWith(href + "/");
</script>

<nav class="rail">
  <img class="logo" src="/logo.png" alt="Kizuna" title="Kizuna" />
  {#each items as item}
    {@const on = active(item.href)}
    <a href={item.href} class="item" class:on aria-current={on ? "page" : undefined}>
      <span class="pill">
        <Icon name={item.icon} fill={on} />
        {#if item.href === "/updates" && settings.values.showUpdatesBadge && updatesBadge.count > 0}
          <span class="badge label-small" aria-label="{updatesBadge.count} unread">{updatesBadge.count > 99 ? "99+" : updatesBadge.count}</span>
        {/if}
      </span>
      <span class="label-medium">{item.label}</span>
    </a>
  {/each}
</nav>

<style>
  .rail {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 12px;
    width: var(--rail-width);
    flex: none;
    padding: 12px 0;
    background: var(--surface-container);
  }
  .logo {
    width: 48px;
    height: 48px;
    margin-bottom: 20px;
  }
  .item {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    width: 100%;
    color: var(--on-surface-variant);
  }
  .pill {
    position: relative;
    display: grid;
    place-items: center;
    width: 56px;
    height: 32px;
    border-radius: 16px;
    transition: background 200ms var(--ease);
  }
  .badge {
    position: absolute;
    top: -2px;
    left: 32px;
    min-width: 16px;
    height: 16px;
    padding: 0 4px;
    box-sizing: border-box;
    border-radius: 8px;
    background: var(--error);
    color: var(--on-error);
    font-size: 11px;
    line-height: 16px;
    text-align: center;
  }
  .item:hover .pill {
    background: color-mix(in srgb, var(--on-surface) 8%, transparent);
  }
  .item.on {
    color: var(--on-surface);
  }
  .item.on .pill {
    background: var(--secondary-container);
    color: var(--on-secondary-container);
  }
  /* Phones on their side: the five tabs fit the height (the last one was cut off). */
  @media (min-width: 601px) and (max-height: 560px) {
    :global(html.mobile) .rail { justify-content: space-evenly; gap: 0; padding: 4px 0 calc(4px + var(--safe-bottom)); overflow-y: auto; }
    :global(html.mobile) .logo { display: none; }
    /* Its colour runs on beside the camera or notch and behind the status bar; the tabs stay clear of both. */
    :global(html.mobile) .rail { --cut: max(0px, var(--safe-left) - 16px); box-sizing: border-box; width: calc(var(--rail-width) + var(--safe-left)); margin-left: calc(-1 * var(--cut)); padding-left: var(--safe-left); }
    :global(html.mobile .shell:not(:has(.incognito-bar))) .rail { margin-top: calc(-1 * var(--safe-top)); padding-top: calc(4px + var(--safe-top)); }
  }
  /* Phones: bottom tab bar (Android bottom bar sizes), above the home indicator. */
  @media (max-width: 600px) {
    .rail {
      flex-direction: row;
      justify-content: space-around;
      gap: 0;
      width: 100%;
      padding: 12px 0 calc(12px + var(--safe-bottom));
    }
    .logo {
      display: none;
    }
    .item {
      flex: 1;
      min-width: 0;
      min-height: 48px;
      -webkit-tap-highlight-color: transparent;
    }
    .item:hover .pill {
      background: none;
    }
    .item.on .pill {
      background: var(--secondary-container);
    }
    /* Narrow phones (SE): keep the pill inside its fifth of the bar. */
    .pill {
      width: min(56px, 100%);
    }
  }
</style>
