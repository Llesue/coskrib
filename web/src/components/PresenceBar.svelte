<script>
  import { anonInitials } from "../lib/format.js";
  import { t } from "../lib/i18n.svelte.js";

  let { users = [], online = 0, editable = false } = $props();

  const self = $derived(users.find((user) => user.isSelf) || null);
  const others = $derived(users.filter((user) => !user.isSelf));
  const typing = $derived(others.filter((user) => user.typing));
  const ordered = $derived(self ? [self, ...others] : others);
  const visibleAvatars = $derived(ordered.slice(0, 4));
  const overflow = $derived(Math.max(0, ordered.length - visibleAvatars.length));

  const typingSummary = $derived.by(() => {
    if (typing.length === 0) return "";
    if (typing.length === 1) return t("{name} 正在输入…", { name: typing[0].name });
    if (typing.length === 2) return t("{name1}、{name2} 正在输入…", { name1: typing[0].name, name2: typing[1].name });
    return t("{name} 等 {count} 人正在输入…", { name: typing[0].name, count: typing.length });
  });

  const statusText = $derived.by(() => {
    if (typing.length > 0) return typingSummary;
    if (others.length > 0) return t("{count} 位成员正在编辑", { count: others.length });
    return editable ? t("只有你在这里") : t("只读模式");
  });

  const namesTitle = $derived(
    ordered
      .map((user) => `${user.name}${user.isSelf ? t("（你）") : ""}${user.typing && !user.isSelf ? t(" · 正在输入") : ""}`)
      .join(t("、")) || t("暂无其他成员"),
  );

  function jumpToUser(user) {
    if (!user || user.isSelf || typeof document === "undefined") return;
    const cursor = document.querySelector(`.remote-cursor[data-client-id="${user.clientId}"]`);
    cursor?.scrollIntoView({ behavior: "smooth", block: "center" });
  }
</script>

<div class="presence-bar" title={t("{names} · 在线 {count} 人", { names: namesTitle, count: online })}>
  {#if visibleAvatars.length > 0}
    <div class="avatar-stack">
      {#each visibleAvatars as user (user.clientId)}
        <button
          type="button"
          class={["presence-avatar", { self: user.isSelf }]}
          style:background-color={user.color}
          title={user.isSelf ? t("{name}（你）", { name: user.name }) : t("跳到 {name} 的光标位置", { name: user.name })}
          aria-label={user.isSelf ? t("{name}（你）", { name: user.name }) : t("跳到 {name} 的光标位置", { name: user.name })}
          disabled={user.isSelf}
          onclick={() => jumpToUser(user)}
        >
          {#if user.avatarUrl}
            <img src={user.avatarUrl} alt="" />
          {:else}
            {anonInitials(user.anonNumber ?? (user.anonName || user.name))}
          {/if}
        </button>
      {/each}
      {#if overflow > 0}
        <span class="presence-avatar more">+{overflow}</span>
      {/if}
    </div>
  {/if}
  <span class={["presence-text", { typing: typing.length > 0 }]} aria-live="polite">
    {#if typing.length > 0}
      <span class="typing-dots" aria-hidden="true"><i></i><i></i><i></i></span>
    {/if}
    <span class="presence-label">{statusText}</span>
  </span>
</div>
