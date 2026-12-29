<script>
  import { anonInitials } from "../lib/format.js";

  let { users = [], online = 0, editable = false } = $props();

  const self = $derived(users.find((user) => user.isSelf) || null);
  const others = $derived(users.filter((user) => !user.isSelf));
  const typing = $derived(others.filter((user) => user.typing));
  const ordered = $derived(self ? [self, ...others] : others);
  const visibleAvatars = $derived(ordered.slice(0, 4));
  const overflow = $derived(Math.max(0, ordered.length - visibleAvatars.length));

  const typingSummary = $derived.by(() => {
    if (typing.length === 0) return "";
    if (typing.length === 1) return `${typing[0].name} 正在输入…`;
    if (typing.length === 2) return `${typing[0].name}、${typing[1].name} 正在输入…`;
    return `${typing[0].name} 等 ${typing.length} 人正在输入…`;
  });

  const statusText = $derived.by(() => {
    if (typing.length > 0) return typingSummary;
    if (others.length > 0) return `${others.length} 位成员正在编辑`;
    return editable ? "只有你在这里" : "只读模式";
  });

  const namesTitle = $derived(
    ordered
      .map((user) => `${user.name}${user.isSelf ? "（你）" : ""}${user.typing && !user.isSelf ? " · 正在输入" : ""}`)
      .join("、") || "暂无其他成员",
  );
</script>

<div class="presence-bar" title={`${namesTitle} · 在线 ${online} 人`}>
  {#if visibleAvatars.length > 0}
    <div class="avatar-stack" aria-hidden="true">
      {#each visibleAvatars as user (user.clientId)}
        <span
          class={["presence-avatar", { self: user.isSelf }]}
          style:background-color={user.color}
        >{anonInitials(user.name)}</span>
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
