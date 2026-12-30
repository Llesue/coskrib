<script>
  import { Check, Search, ShieldOff, UserMinus, Users, X } from "lucide-svelte";
  import { Dialog } from "bits-ui";
  import { api } from "../lib/api.js";
  import { anonColor, anonInitials, anonNumberFromName } from "../lib/format.js";
  import { toast } from "../lib/toast.svelte.js";
  import { t, dateLocale } from "../lib/i18n.svelte.js";

  let { open = false, slug, onClose, onChanged, onPendingCount } = $props();

  let members = $state([]);
  let bans = $state([]);
  let requests = $state([]);
  let loading = $state(false);
  let error = $state("");
  let tab = $state("members");
  let query = $state("");
  let actionBusy = $state("");
  let confirmId = $state("");

  const pendingRequests = $derived(requests.filter((r) => r.status === "pending"));
  const sortedRequests = $derived(
    requests
      .slice()
      .sort((a, b) => Number(b.status === "pending") - Number(a.status === "pending")),
  );
  const filteredMembers = $derived.by(() => {
    const q = query.trim().toLowerCase();
    return members.filter((item) => {
      if (!q) return true;
      return [item.nickname, item.anonName, item.identityId]
        .filter(Boolean)
        .some((value) => String(value).toLowerCase().includes(q));
    });
  });
  const filteredBans = $derived.by(() => {
    const q = query.trim().toLowerCase();
    return bans.filter((item) => {
      if (!q) return true;
      return [item.nickname, item.anonName, item.identityId]
        .filter(Boolean)
        .some((value) => String(value).toLowerCase().includes(q));
    });
  });

  function nameFor(item) {
    return item?.nickname || item?.anonName || (item?.identityId || "").slice(0, 8);
  }

  function formatTime(ts) {
    if (!ts) return "";
    try {
      return new Date(ts * 1000).toLocaleString(dateLocale(), {
        month: "2-digit",
        day: "2-digit",
        hour: "2-digit",
        minute: "2-digit",
        hour12: false,
      });
    } catch {
      return String(ts);
    }
  }

  async function load() {
    if (!slug) return;
    loading = true;
    error = "";
    try {
      const [membersRes, requestsRes] = await Promise.all([api.members(slug), api.requests(slug)]);
      if (!open) return;
      members = membersRes.members || [];
      bans = membersRes.bans || [];
      requests = requestsRes.requests || [];
      onPendingCount?.(pendingRequests.length);
    } catch (err) {
      if (open) error = err?.message || t("加载成员失败");
    } finally {
      if (open) loading = false;
    }
  }

  async function confirmRemove(member) {
    if (actionBusy) return;
    actionBusy = `remove:${member.identityId}`;
    try {
      await api.removeMember(slug, member.identityId);
      toast.success(t("已移除成员并禁止其再次访问"));
      confirmId = "";
      await load();
      onChanged?.();
    } catch (err) {
      toast.error(err?.message || t("移除成员失败"));
    } finally {
      actionBusy = "";
    }
  }

  async function unban(item) {
    if (actionBusy) return;
    actionBusy = `unban:${item.identityId}`;
    try {
      await api.unbanMember(slug, item.identityId);
      toast.success(t("已解除封禁，对方可以重新访问"));
      await load();
      onChanged?.();
    } catch (err) {
      toast.error(err?.message || t("解除封禁失败"));
    } finally {
      actionBusy = "";
    }
  }

  async function decideRequest(item, approve) {
    if (actionBusy) return;
    actionBusy = `request:${item.identityId}`;
    try {
      if (approve) await api.approveRequest(slug, item.identityId);
      else await api.rejectRequest(slug, item.identityId);
      toast.success(approve ? t("已批准编辑申请") : t("已拒绝编辑申请"));
      await load();
      onChanged?.();
    } catch (err) {
      toast.error(err?.message || t("处理编辑申请失败"));
    } finally {
      actionBusy = "";
    }
  }

  $effect(() => {
    if (!open) return;
    tab = "members";
    query = "";
    confirmId = "";
    error = "";
    load();
  });
</script>

<Dialog.Root {open} onOpenChange={(next) => { if (!next) onClose?.(); }}>
  <Dialog.Portal>
    <Dialog.Overlay class="modal-overlay" />
    <Dialog.Content class="modal-card members-modal">
      <div class="modal-scroll">
        <div class="modal-head">
          <div>
            <Dialog.Title class="modal-title">{t("成员管理")}</Dialog.Title>
            <Dialog.Description class="modal-desc">
              {t("管理 /{slug} 的成员、编辑申请与已移除用户。", { slug })}
            </Dialog.Description>
          </div>
          <Dialog.Close class="icon-btn" aria-label={t("关闭成员管理")}>
            <X size={17} strokeWidth={2} />
          </Dialog.Close>
        </div>

        <div class="members-tabs" role="tablist" aria-label={t("成员管理分类")}>
          <button
            class={["members-tab", { active: tab === "members" }]}
            type="button"
            role="tab"
            aria-selected={tab === "members"}
            onclick={() => { tab = "members"; confirmId = ""; }}
          >
            <Users size={14} strokeWidth={2} /> {t("成员")} <span>{members.length}</span>
          </button>
          <button
            class={["members-tab", { active: tab === "requests" }]}
            type="button"
            role="tab"
            aria-selected={tab === "requests"}
            onclick={() => { tab = "requests"; confirmId = ""; }}
          >
            {t("编辑申请")} <span>{pendingRequests.length}</span>
          </button>
          <button
            class={["members-tab", { active: tab === "bans" }]}
            type="button"
            role="tab"
            aria-selected={tab === "bans"}
            onclick={() => { tab = "bans"; confirmId = ""; }}
          >
            <ShieldOff size={14} strokeWidth={2} /> {t("已移除")} <span>{bans.length}</span>
          </button>
        </div>

        {#if loading}
          <p class="members-empty">{t("正在加载成员…")}</p>
        {:else if error}
          <p class="form-error" role="alert">{error}</p>
        {:else if tab === "members"}
          {#if members.length > 0}
            <label class="members-search">
              <Search size={15} strokeWidth={2.1} aria-hidden="true" />
              <input
                type="search"
                value={query}
                oninput={(event) => (query = event.currentTarget.value)}
                placeholder={t("搜索成员昵称或 Anon 编号")}
                aria-label={t("搜索成员")}
              />
            </label>
          {/if}
          {#if filteredMembers.length === 0}
            <p class="members-empty">{members.length === 0 ? t("还没有成员。") : t("没有匹配的成员。")}</p>
          {:else}
            <ul class="members-list">
              {#each filteredMembers as member (member.identityId)}
                <li class={["members-row", { confirming: confirmId === member.identityId }]}>
                  <span
                    class="member-avatar"
                    style:background-color={anonColor(anonNumberFromName(member.anonName))}
                    aria-hidden="true"
                  >
                    {#if member.avatarUrl}
                      <img src={member.avatarUrl} alt="" />
                    {:else}
                      {anonInitials(member.anonName)}
                    {/if}
                  </span>
                  <div class="member-copy">
                    <strong>
                      {nameFor(member)}
                      {#if member.isOwner}<span class="owner-pill">Owner</span>{/if}
                    </strong>
                    <span class="member-meta">
                      {t("加入于 {time}", { time: formatTime(member.joinedAt) })}
                      {#if member.lastOpenedAt}
                        {t(" · 最近打开 {time}", { time: formatTime(member.lastOpenedAt) })}
                      {/if}
                    </span>
                  </div>
                  {#if !member.isOwner}
                    {#if confirmId === member.identityId}
                      <div class="member-confirm">
                        <span>{t("移除并禁止再次访问？")}</span>
                        <button
                          class="btn btn-danger-ghost btn-sm"
                          type="button"
                          onclick={() => confirmRemove(member)}
                          disabled={!!actionBusy}
                        >
                          {t("确认移除")}
                        </button>
                        <button class="btn btn-ghost btn-sm" type="button" onclick={() => (confirmId = "")} disabled={!!actionBusy}>
                          {t("取消")}
                        </button>
                      </div>
                    {:else}
                      <button
                        class="btn btn-ghost btn-sm"
                        type="button"
                        onclick={() => (confirmId = member.identityId)}
                        disabled={!!actionBusy}
                      >
                        <UserMinus size={14} strokeWidth={2} /> {t("移除")}
                      </button>
                    {/if}
                  {/if}
                </li>
              {/each}
            </ul>
          {/if}
        {:else if tab === "requests"}
          {#if sortedRequests.length === 0}
            <p class="members-empty">{t("还没有编辑申请。")}</p>
          {:else}
            <ul class="members-list">
              {#each sortedRequests as req (req.identityId)}
                <li class="members-row">
                  <div class="member-copy">
                    <strong>
                      {nameFor(req)}
                      <span class={["member-status", req.status]}>{req.status === "pending" ? t("待处理") : req.status === "approved" ? t("已批准") : t("已拒绝")}</span>
                    </strong>
                    {#if req.message}<span class="member-message">{req.message}</span>{/if}
                    <span class="member-meta">{t("申请于 {time}", { time: formatTime(req.createdAt) })}</span>
                  </div>
                  {#if req.status === "pending"}
                    <div class="owner-request-actions">
                      <button
                        class="btn btn-ink btn-sm"
                        type="button"
                        onclick={() => decideRequest(req, true)}
                        disabled={!!actionBusy}
                      >
                        <Check size={13} strokeWidth={2.2} /> {t("批准")}
                      </button>
                      <button
                        class="btn btn-ghost btn-sm"
                        type="button"
                        onclick={() => decideRequest(req, false)}
                        disabled={!!actionBusy}
                      >
                        {t("拒绝")}
                      </button>
                    </div>
                  {/if}
                </li>
              {/each}
            </ul>
          {/if}
        {:else}
          {#if bans.length > 0}
            <label class="members-search">
              <Search size={15} strokeWidth={2.1} aria-hidden="true" />
              <input
                type="search"
                value={query}
                oninput={(event) => (query = event.currentTarget.value)}
                placeholder={t("搜索已移除用户")}
                aria-label={t("搜索已移除用户")}
              />
            </label>
          {/if}
          {#if filteredBans.length === 0}
            <p class="members-empty">{bans.length === 0 ? t("没有被移除或封禁的用户。") : t("没有匹配的用户。")}</p>
          {:else}
            <ul class="members-list">
              {#each filteredBans as item (item.identityId)}
                <li class="members-row">
                  <span
                    class="member-avatar banned"
                    style:background-color={anonColor(anonNumberFromName(item.anonName))}
                    aria-hidden="true"
                  >
                    {anonInitials(item.anonName)}
                  </span>
                  <div class="member-copy">
                    <strong>{nameFor(item)}</strong>
                    <span class="member-meta">{t("移除于 {time}", { time: formatTime(item.createdAt) })}</span>
                  </div>
                  <button
                    class="btn btn-ghost btn-sm"
                    type="button"
                    onclick={() => unban(item)}
                    disabled={!!actionBusy}
                  >
                    {t("解除封禁")}
                  </button>
                </li>
              {/each}
            </ul>
          {/if}
        {/if}
      </div>
    </Dialog.Content>
  </Dialog.Portal>
</Dialog.Root>
