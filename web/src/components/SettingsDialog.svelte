<script>
  import {
    Check,
    Copy,
    Globe,
    KeyRound,
    Link2,
    LockKeyhole,
    ShieldAlert,
    Trash2,
    X,
  } from "lucide-svelte";
  import { Dialog, Switch } from "bits-ui";
  import QRCode from "qrcode";
  import { api, ApiError } from "../lib/api.js";
  import { copyText } from "../lib/format.js";
  import { toast } from "../lib/toast.svelte.js";
  import { t, dateLocale } from "../lib/i18n.svelte.js";

  let { open = false, slug, article, onClose, onChanged, onRequestDelete } = $props();

  let chosenVisibility = $state("public");
  let pin = $state("");
  let pinError = $state("");
  let busy = $state("");
  let copied = $state(false);
  let ownerLogs = $state([]);
  let failuresRecent = $state(0);
  let upgradeSuggested = $state(false);
  let pinUpgraded = $state(false);
  let logsLoading = $state(false);
  let shares = $state([]);
  let devices = $state([]);
  let stats = $state(null);
  let extrasLoading = $state(false);
  let actionBusy = $state("");
  let newShareUrl = $state("");
  let newShareRole = $state("");
  let shareCopied = $state(false);
  let recoveryCode = $state("");
  let recoveryBusy = $state(false);
  let pairInfo = $state(null);
  let pairQr = $state("");
  let pairBusy = $state(false);

  const shareUrl = $derived(typeof window !== "undefined" ? `${window.location.origin}/${slug}` : `/${slug}`);

  const PIN_PATTERN = /^(\d{4}|(?=.*[A-Za-z])(?=.*\d)[A-Za-z0-9]{6,10})$/;

  $effect(() => {
    if (open) {
      chosenVisibility = article.visibility;
      pin = "";
      pinError = "";
      busy = "";
      copied = false;
      ownerLogs = [];
      failuresRecent = 0;
      upgradeSuggested = false;
      pinUpgraded = false;
      shares = [];
      devices = [];
      stats = null;
      newShareUrl = "";
      shareCopied = false;
      recoveryCode = "";
      pairInfo = null;
      pairQr = "";
      if (article.isOwner) {
        logsLoading = true;
        loadOwnerExtras();
        api
          .ownerLogs(slug)
          .then((result) => {
            if (!open) return;
            ownerLogs = result.logs || [];
            failuresRecent = result.failuresRecent || 0;
            upgradeSuggested = !!result.upgradeSuggested;
            pinUpgraded = !!result.pinUpgraded;
          })
          .catch(() => {})
          .finally(() => {
            logsLoading = false;
          });
      }
    }
  });

  async function loadOwnerExtras() {
    if (!slug) return;
    extrasLoading = true;
    try {
      const [sharesRes, devicesRes, statsRes] = await Promise.allSettled([
        api.shares(slug),
        api.devices(slug),
        api.stats(slug),
      ]);
      if (!open) return;
      if (sharesRes.status === "fulfilled") shares = sharesRes.value.shares || [];
      if (devicesRes.status === "fulfilled") devices = devicesRes.value.devices || [];
      if (statsRes.status === "fulfilled") stats = statsRes.value;
    } finally {
      if (open) extrasLoading = false;
    }
  }

  async function createShare(role) {
    if (actionBusy) return;
    actionBusy = `share:${role}`;
    try {
      const created = await api.createShare(slug, role, "");
      newShareUrl = created.url || "";
      newShareRole = role;
      shareCopied = false;
      toast.success(role === "comment" ? t("已创建评论分享链接") : t("已创建只读分享链接"));
      const res = await api.shares(slug);
      shares = res.shares || [];
    } catch (err) {
      toast.error(err?.message || t("创建分享链接失败"));
    } finally {
      actionBusy = "";
    }
  }

  async function copyShareUrl(url, isNew = false) {
    const ok = await copyText(url);
    if (ok) {
      if (isNew) {
        shareCopied = true;
        setTimeout(() => (shareCopied = false), 1800);
      }
      toast.success(t("链接已复制"));
    } else {
      toast.error(t("复制失败，请手动复制链接"));
    }
  }

  async function revokeShare(shareId) {
    if (actionBusy) return;
    actionBusy = `revoke-share:${shareId}`;
    try {
      await api.revokeShare(slug, shareId);
      toast.success(t("分享链接已撤销"));
      const res = await api.shares(slug);
      shares = res.shares || [];
    } catch (err) {
      toast.error(err?.message || t("撤销失败"));
    } finally {
      actionBusy = "";
    }
  }

  async function generateRecovery() {
    if (recoveryBusy) return;
    recoveryBusy = true;
    try {
      const result = await api.generateRecovery(slug);
      recoveryCode = result.code || result.recoveryCode || "";
      toast.success(t("已生成新的恢复码，请妥善保存"));
    } catch (err) {
      toast.error(err?.message || t("生成恢复码失败"));
    } finally {
      recoveryBusy = false;
    }
  }

  async function generatePair() {
    if (pairBusy) return;
    pairBusy = true;
    try {
      const result = await api.createPair(slug, "");
      pairInfo = result;
      pairQr = "";
      try {
        pairQr = await QRCode.toDataURL(result.url, {
          width: 420,
          margin: 1,
          errorCorrectionLevel: "M",
          color: { dark: "#211c16", light: "#fffdf7" },
        });
      } catch {
        pairQr = "";
      }
      toast.success(t("已生成一次性配对链接（10 分钟内有效）"));
    } catch (err) {
      toast.error(err?.message || t("生成配对链接失败"));
    } finally {
      pairBusy = false;
    }
  }

  async function revokeDevice(device) {
    if (actionBusy || !device.revocable || device.current) return;
    actionBusy = `device:${device.id}`;
    try {
      await api.revokeDevice(slug, device.id);
      toast.success(t("设备已撤销"));
      const res = await api.devices(slug);
      devices = res.devices || [];
    } catch (err) {
      toast.error(err?.message || t("撤销设备失败"));
    } finally {
      actionBusy = "";
    }
  }

  function isPrivatePinValid() {
    return PIN_PATTERN.test(pin);
  }

  function logLabel(event) {
    const labels = {
      pin_failed: "密码尝试失败",
      pin_unlocked: "密码验证成功",
      pin_changed: "修改进入密码",
      settings_changed: "修改文章设置",
      article_claimed: "认领 Owner",
      article_created: "创建文章",
      article_deleted: "删除文章",
      upload_added: "上传图片",
      upload_deleted: "删除图片",
    };
    return labels[event] ? t(labels[event], undefined, "log") : event;
  }

  function formatLogTime(ts) {
    try {
      return new Date(ts * 1000).toLocaleString(dateLocale(), { hour12: false });
    } catch {
      return String(ts);
    }
  }

  async function patch(patchPayload, tag, { after } = {}) {
    if (busy) return false;
    busy = tag;
    try {
      const result = await api.patchArticle(slug, patchPayload);
      if (after) after(result);
      await onChanged?.();
      return true;
    } catch (err) {
      if (err instanceof ApiError) {
        if (err.code === "invalid_pin" || err.code === "pin_required") {
          pinError = t("请输入 4 位数字 PIN，或 6–10 位字母数字混合密码");
        } else if (err.code === "owner_only") {
          toast.error(t("只有 Owner 可以修改文档设置"));
        } else {
          toast.error(err.message || t("保存失败，请稍后重试"));
        }
      } else {
        toast.error(t("保存失败，请稍后重试"));
      }
      return false;
    } finally {
      busy = "";
    }
  }

  async function handlePinSubmit(event) {
    event.preventDefault();
    pinError = "";
    if (!isPrivatePinValid()) {
      pinError = t("密码必须是 4 位数字 PIN，或 6–10 位字母数字混合密码（至少含一个字母和一个数字）");
      return;
    }
    const wasPrivate = article.visibility === "private";
    const ok = await patch({ visibility: "private", pin }, "pin", {
      after: () => {
        chosenVisibility = "private";
        pin = "";
      },
    });
    if (ok) {
      toast.success(wasPrivate ? t("进入密码已更新，其他成员需要重新输入新密码") : t("已设为私密文档，其他访客需要输入密码才能进入"));
    }
  }

  async function handleMakePublic() {
    const ok = await patch({ visibility: "public" }, "visibility", {
      after: () => {
        chosenVisibility = "public";
        pin = "";
        pinError = "";
      },
    });
    if (ok) toast.success(t("已转为公开文档"));
  }

  async function handleLockChange(checked) {
    const ok = await patch({ locked: checked }, "lock");
    if (ok) toast.success(checked ? t("已锁定：新访客只读，现有成员可继续编辑") : t("已解锁：新访客现在可以加入编辑"));
  }

  async function handleIndexableChange(checked) {
    const ok = await patch({ indexable: checked }, "indexable");
    if (ok) toast.success(checked ? t("已允许搜索引擎收录") : t("已禁止搜索引擎收录，并从 sitemap 移除"));
  }

  async function handleCopy() {
    const ok = await copyText(shareUrl);
    if (ok) {
      copied = true;
      setTimeout(() => (copied = false), 1800);
      toast.success(t("链接已复制"));
    } else {
      toast.error(t("复制失败，请手动复制地址栏链接"));
    }
  }

  function handlePinInput(event) {
    pin = event.currentTarget.value.replace(/\s+/g, "").slice(0, 10);
    pinError = "";
  }
</script>

<Dialog.Root {open} onOpenChange={(next) => { if (!next) onClose?.(); }}>
  <Dialog.Portal>
    <Dialog.Overlay class="modal-overlay" />
    <Dialog.Content class="modal-card">
      <div class="modal-scroll">
      <div class="modal-head">
        <div>
          <Dialog.Title class="modal-title">{t("文章设置")}</Dialog.Title>
          <Dialog.Description class="modal-desc">{t("管理 /{slug} 的可见性、编辑权限与收录方式。", { slug })}</Dialog.Description>
        </div>
        <Dialog.Close class="icon-btn" aria-label={t("关闭设置")}>
          <X size={17} strokeWidth={2} />
        </Dialog.Close>
      </div>

      <div class="settings-body">
        <section class="settings-section">
          <h3 class="settings-heading">{t("谁可以进入")}</h3>
          <div class="choice-grid choice-grid-compact" role="radiogroup" aria-label={t("可见性")}>
            <button
              type="button"
              class={["choice-card", { active: chosenVisibility === "public" }]}
              role="radio"
              aria-checked={chosenVisibility === "public"}
              onclick={() => { chosenVisibility = "public"; pinError = ""; }}
            >
              <span class="choice-icon"><Globe size={18} strokeWidth={1.9} /></span>
              <span class="choice-copy">
                <span class="choice-title">{t("公开")}</span>
                <span class="choice-desc">{t("拿到链接的人都能查看；未锁定时可直接编辑。")}</span>
              </span>
            </button>
            <button
              type="button"
              class={["choice-card", { active: chosenVisibility === "private" }]}
              role="radio"
              aria-checked={chosenVisibility === "private"}
              onclick={() => { chosenVisibility = "private"; pinError = ""; }}
            >
              <span class="choice-icon"><LockKeyhole size={18} strokeWidth={1.9} /></span>
              <span class="choice-copy">
                <span class="choice-title">{t("私密")}</span>
                <span class="choice-desc">{t("需要 4 位数字 PIN 或 6–10 位字母数字密码才能进入，不会被收录。")}</span>
              </span>
            </button>
          </div>

          {#if chosenVisibility === "private"}
            <form class="settings-pin-form" onsubmit={handlePinSubmit}>
              {#if upgradeSuggested && !pinUpgraded}
                <div class="owner-security-alert" role="alert">
                  <ShieldAlert size={16} strokeWidth={2} />
                  <span>{t("近期有 {count} 次密码尝试失败，建议把 4 位 PIN 升级为 6–10 位字母数字混合密码。", { count: failuresRecent })}</span>
                </div>
              {/if}
              <label class="field-label" for="settings-pin">
                {article.visibility === "private"
                  ? pinUpgraded
                    ? t("修改进入密码（6–10 位字母数字）")
                    : t("修改进入密码")
                  : t("设置进入密码")}
              </label>
              <div class="settings-pin-row">
                <div class={["input-with-icon pin-inline", { "has-error": !!pinError }]}>
                  <KeyRound size={16} strokeWidth={2} aria-hidden="true" />
                  <input
                    id="settings-pin"
                    type="text"
                    inputmode="text"
                    maxlength="10"
                    autocomplete="off"
                    placeholder={t("4 位 PIN，或 6–10 位字母数字")}
                    value={pin}
                    oninput={handlePinInput}
                    disabled={!!busy}
                  />
                </div>
                <button class="btn btn-ink" type="submit" disabled={!!busy || !isPrivatePinValid()}>
                  {#if busy === "pin"}
                    <span class="spinner" aria-hidden="true"></span> {t("保存中…")}
                  {:else if article.visibility === "private"}
                    {t("更新密码")}
                  {:else}
                    {t("设为私密")}
                  {/if}
                </button>
              </div>
              {#if pinError}
                <p class="form-error" role="alert">{pinError}</p>
              {:else}
                <p class="field-hint">
                  {article.visibility === "private"
                    ? t("更新后，除 Owner 外的所有成员都需要用新密码重新进入，实时连接会短暂断开。")
                    : t("设为私密后，现有成员的实时连接会断开，输入新密码后重新进入。")}
                </p>
              {/if}
            </form>
          {:else if article.visibility === "private"}
            <div class="settings-inline-action">
              <p class="field-hint">{t("转为公开后，拿到链接的人都能查看，未锁定时可直接编辑。你可以随时在下方关闭搜索引擎收录。")}</p>
              <button class="btn btn-ghost" type="button" onclick={handleMakePublic} disabled={!!busy}>
                {#if busy === "visibility"}
                  <span class="spinner" aria-hidden="true"></span> {t("处理中…")}
                {:else}
                  {t("转为公开")}
                {/if}
              </button>
            </div>
          {:else}
            <p class="field-hint">{t("当前是公开文档，所有拿到链接的人都能打开。")}</p>
          {/if}
        </section>

        <section class="settings-section">
          <div class="setting-row">
            <div class="setting-copy">
              <h3 class="settings-heading">{t("锁定编辑")}</h3>
              <p class="settings-desc">{t("锁定后新访客只能阅读；已加入的成员和 Owner 仍可继续实时编辑。解锁后新访客重新可以参与。")}</p>
            </div>
            <Switch.Root
              class="switch"
              checked={article.locked}
              onCheckedChange={handleLockChange}
              disabled={!!busy}
              aria-label={t("锁定编辑")}
            >
              <Switch.Thumb class="switch-thumb" />
            </Switch.Root>
          </div>
        </section>

        <section class="settings-section">
          <div class="setting-row">
            <div class="setting-copy">
              <h3 class="settings-heading">{t("允许搜索引擎收录")}</h3>
              <p class="settings-desc">
                {#if article.visibility === "private"}
                  {t("私密文档永远不会被搜索引擎收录，也不会出现在 sitemap 中。")}
                {:else}
                  {t("关闭后文章仍可通过链接访问，但会加上 noindex 并从 sitemap 移除。")}
                {/if}
              </p>
            </div>
            <Switch.Root
              class="switch"
              checked={article.visibility === "public" && article.indexable}
              onCheckedChange={handleIndexableChange}
              disabled={!!busy || article.visibility === "private"}
              aria-label={t("允许搜索引擎收录")}
            >
              <Switch.Thumb class="switch-thumb" />
            </Switch.Root>
          </div>
        </section>

        <section class="settings-section">
          <h3 class="settings-heading">{t("分享链接")}</h3>
          <div class="share-row">
            <div class="share-url"><Link2 size={15} strokeWidth={2} aria-hidden="true" /><span>{shareUrl}</span></div>
            <button class="btn btn-ghost btn-sm" type="button" onclick={handleCopy}>
              {#if copied}<Check size={14} strokeWidth={2.2} /> {t("已复制")}{:else}<Copy size={14} strokeWidth={2} /> {t("复制")}{/if}
            </button>
          </div>
          {#if article.isOwner}
            <div class="settings-share-actions">
              <button class="btn btn-ghost btn-sm" type="button" onclick={() => createShare("read")} disabled={!!actionBusy}>
                <Link2 size={14} strokeWidth={2} /> {t("创建只读分享链接")}
              </button>
              <button class="btn btn-ghost btn-sm" type="button" onclick={() => createShare("comment")} disabled={!!actionBusy}>
                <Link2 size={14} strokeWidth={2} /> {t("创建评论分享链接")}
              </button>
            </div>
            <p class="field-hint">{t("只读链接可查看私密/锁定文章但不能编辑；评论链接可查看和评论，也不能编辑正文。")}</p>
            {#if newShareUrl}
              <div class="share-row share-new-row">
                <div class="share-url">
                  <span class="share-tag">{newShareRole === "comment" ? t("评论", undefined, "role") : t("只读")}</span>
                  <span>{newShareUrl}</span>
                </div>
                <button class="btn btn-ghost btn-sm" type="button" onclick={() => copyShareUrl(newShareUrl, true)}>
                  {#if shareCopied}<Check size={14} strokeWidth={2.2} /> {t("已复制")}{:else}<Copy size={14} strokeWidth={2} /> {t("复制")}{/if}
                </button>
              </div>
              <p class="field-hint">{t("链接里的访问令牌只显示这一次，请现在复制保存。")}</p>
            {/if}
            {#if shares.length > 0}
              <ul class="settings-share-list">
                {#each shares as share (share.id)}
                  <li class={{ revoked: !share.active }}>
                    <span class="settings-share-role">{share.role === "comment" ? t("评论", undefined, "role") : t("只读")}</span>
                    <span class="settings-share-meta">
                      {share.label || t("无备注")} · {formatLogTime(share.createdAt)}
                      {#if !share.active} · {t("已撤销")}{/if}
                    </span>
                    {#if share.active}
                      <button class="btn btn-ghost btn-sm" type="button" onclick={() => revokeShare(share.id)} disabled={!!actionBusy}>
                        {t("撤销", undefined, "revoke")}
                      </button>
                    {/if}
                  </li>
                {/each}
              </ul>
            {/if}
          {/if}
        </section>

        {#if article.isOwner}
          <section class="settings-section">
            <h3 class="settings-heading">{t("访问统计")}</h3>
            {#if stats}
              <div class="owner-stats-grid">
                <div><strong>{stats.views}</strong><span>{t("总访问")}</span></div>
                <div><strong>{stats.unique}</strong><span>{t("独立访客")}</span></div>
                <div><strong>{stats.todayViews}</strong><span>{t("今日访问")}</span></div>
                <div><strong>{stats.todayUnique}</strong><span>{t("今日访客")}</span></div>
              </div>
              <p class="field-hint">{t("公开访问按天做哈希去重统计，不保存原始 IP。")}</p>
            {:else}
              <p class="field-hint">{t("暂无统计数据。")}</p>
            {/if}
          </section>

          <section class="settings-section">
            <h3 class="settings-heading">{t("Owner 恢复与设备配对")}</h3>
            <div class="owner-recovery-block">
              <div class="owner-recovery-copy">
                <strong>{t("恢复码")}</strong>
                <p class="field-hint">{t("在其他浏览器输入恢复码即可重新获得 Owner 权限；恢复码只保存哈希，请妥善保管。")}</p>
              </div>
              <button class="btn btn-ghost btn-sm" type="button" onclick={generateRecovery} disabled={recoveryBusy}>
                {recoveryBusy ? t("生成中…") : recoveryCode ? t("重新生成恢复码") : t("生成恢复码")}
              </button>
            </div>
            {#if recoveryCode}
              <div class="share-row">
                <div class="share-url"><KeyRound size={15} strokeWidth={2} aria-hidden="true" /><span>{recoveryCode}</span></div>
                <button class="btn btn-ghost btn-sm" type="button" onclick={() => copyShareUrl(recoveryCode)}>
                  <Copy size={14} strokeWidth={2} /> {t("复制")}
                </button>
              </div>
              <p class="field-hint">{t("恢复码只显示这一次；重新生成会使旧恢复码立即失效。")}</p>
            {/if}

            <div class="owner-recovery-block">
              <div class="owner-recovery-copy">
                <strong>{t("扫码配对 / 新设备 Owner 登录")}</strong>
                <p class="field-hint">{t("生成一次性配对链接（10 分钟内有效），在另一台设备的浏览器打开即可成为 Owner 设备。")}</p>
              </div>
              <button class="btn btn-ghost btn-sm" type="button" onclick={generatePair} disabled={pairBusy}>
                {pairBusy ? t("生成中…") : t("生成配对链接")}
              </button>
            </div>
            {#if pairInfo}
              {#if pairQr}
                <div class="pair-qr">
                  <img src={pairQr} alt={t("Owner 配对二维码")} width="210" height="210" />
                  <p class="field-hint">{t("用 Android 客户端「设置 → 扫描二维码」扫描，10 分钟内有效，只能使用一次。")}</p>
                </div>
              {/if}
              <div class="share-row">
                <div class="share-url"><Link2 size={15} strokeWidth={2} aria-hidden="true" /><span>{pairInfo.url}</span></div>
                <button class="btn btn-ghost btn-sm" type="button" onclick={() => copyShareUrl(pairInfo.url)}>
                  <Copy size={14} strokeWidth={2} /> {t("复制")}
                </button>
              </div>
              <p class="field-hint">{t("配对码：")}<code>{pairInfo.token}</code>{t(" · 10 分钟内有效，只能使用一次。")}</p>
            {/if}

            <div class="owner-subhead">{t("已配对设备（{count}）", { count: devices.length })}</div>
            {#if devices.length === 0}
              <p class="field-hint">{t("还没有设备记录。")}</p>
            {:else}
              <ul class="owner-device-list">
                {#each devices as device (device.id)}
                  <li>
                    <div class="owner-device-copy">
                      <strong>{device.label || t("设备")}</strong>
                      {#if device.current}<span class="owner-pill">{t("当前设备")}</span>{/if}
                      {#if device.primary}<span class="owner-pill muted">{t("主凭证")}</span>{/if}
                      <span class="owner-log-meta">
                        {t("创建于 {time}", { time: formatLogTime(device.createdAt) })}
                        {#if device.lastSeenAt}{t(" · 最近使用 {time}", { time: formatLogTime(device.lastSeenAt) })}{/if}
                      </span>
                    </div>
                    {#if device.revocable && !device.current}
                      <button class="btn btn-ghost btn-sm" type="button" onclick={() => revokeDevice(device)} disabled={!!actionBusy}>
                        {t("撤销", undefined, "revoke")}
                      </button>
                    {/if}
                  </li>
                {/each}
              </ul>
            {/if}
          </section>
        {/if}

        {#if article.isOwner}
          <section class="settings-section">
            <h3 class="settings-heading">{t("安全与操作日志")}</h3>
            {#if failuresRecent > 0}
              <p class="settings-desc">{t("最近 10 分钟有 {count} 次进入密码尝试失败。", { count: failuresRecent })}</p>
            {/if}
            {#if logsLoading}
              <p class="field-hint">{t("正在加载日志…")}</p>
            {:else if ownerLogs.length === 0}
              <p class="field-hint">{t("还没有安全或操作记录。")}</p>
            {:else}
              <ul class="owner-log-list">
                {#each ownerLogs.slice(0, 12) as item (item.id)}
                  <li class={["owner-log-item", item.severity]}>
                    <span class="owner-log-event">{logLabel(item.event)}</span>
                    <span class="owner-log-meta">{item.actor || t("匿名")} · {formatLogTime(item.ts)}</span>
                  </li>
                {/each}
              </ul>
            {/if}
          </section>
        {/if}

        <section class="settings-section danger-zone">
          <div class="setting-row">
            <div class="setting-copy">
              <h3 class="settings-heading danger-title"><ShieldAlert size={15} strokeWidth={2} /> {t("危险操作")}</h3>
              <p class="settings-desc">{t("删除后文章会进入回收站并保留 30 天，期间可在「个人设置」中恢复；30 天后内容、图片、权限与历史会被永久清除。")}</p>
            </div>
            <button class="btn btn-danger-ghost" type="button" onclick={() => onRequestDelete?.()}>
              <Trash2 size={15} strokeWidth={2} /> {t("删除文章")}
            </button>
          </div>
        </section>
      </div>
      </div>
    </Dialog.Content>
  </Dialog.Portal>
</Dialog.Root>
