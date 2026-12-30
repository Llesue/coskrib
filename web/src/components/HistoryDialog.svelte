<script>
  import { Dialog } from "bits-ui";
  import { Clock, History, RotateCcw, Save, X } from "lucide-svelte";
  import { api } from "../lib/api.js";
  import { toast } from "../lib/toast.svelte.js";
  import { t, dateLocale } from "../lib/i18n.svelte.js";

  let { open = false, slug, article, onClose, onRestored } = $props();

  let snapshots = $state([]);
  let logs = $state([]);
  let loading = $state(false);
  let selectedId = $state(null);
  let diff = $state(null);
  let diffLoading = $state(false);
  let label = $state("");
  let creating = $state(false);
  let restoring = $state(false);

  $effect(() => {
    if (open) {
      load();
    } else {
      selectedId = null;
      diff = null;
    }
  });

  async function load() {
    loading = true;
    try {
      const [historyRes, logsRes] = await Promise.allSettled([
        api.history(slug),
        api.ownerLogs(slug),
      ]);
      if (historyRes.status === "fulfilled") {
        snapshots = historyRes.value.snapshots || [];
      }
      if (logsRes.status === "fulfilled") {
        logs = logsRes.value.logs || [];
      }
    } catch (err) {
      toast.error(err?.message || t("加载历史版本失败"));
    } finally {
      loading = false;
    }
  }

  function logLabel(event) {
    const labels = {
      article_created: "创建文章",
      article_claimed: "认领 Owner",
      article_deleted: "移入回收站",
      article_restored: "从回收站恢复",
      pin_failed: "密码尝试失败",
      pin_unlocked: "密码验证成功",
      pin_changed: "修改进入密码",
      settings_changed: "修改文章设置",
      member_removed: "移除成员",
      edit_requested: "申请编辑权限",
      edit_approved: "批准编辑申请",
      edit_rejected: "拒绝编辑申请",
      share_created: "创建分享链接",
      share_revoked: "撤销分享链接",
      share_opened: "打开分享链接",
      comment_added: "发表评论",
      comment_resolved: "处理评论",
      comment_deleted: "删除评论",
      snapshot_created: "保存快照",
      snapshot_restored: "恢复历史快照",
      recovery_code_generated: "生成恢复码",
      recovery_failed: "恢复码验证失败",
      owner_recovered: "通过恢复码恢复 Owner",
      pair_token_created: "生成配对码",
      device_paired: "新设备配对",
      device_revoked: "撤销设备",
      upload_added: "上传图片",
      upload_deleted: "删除图片",
    };
    return labels[event] ? t(labels[event], undefined, "log") : event;
  }

  function formatTime(ts) {
    try {
      return new Date(ts * 1000).toLocaleString(dateLocale(), { hour12: false });
    } catch {
      return String(ts);
    }
  }

  async function createSnapshot(event) {
    event.preventDefault();
    if (creating) return;
    creating = true;
    try {
      const result = await api.createSnapshot(slug, label.trim());
      snapshots = result.snapshots || snapshots;
      label = "";
      toast.success(t("已保存当前版本快照"));
    } catch (err) {
      toast.error(err?.message || t("保存快照失败"));
    } finally {
      creating = false;
    }
  }

  async function selectSnapshot(snapshot) {
    selectedId = snapshot.id;
    diffLoading = true;
    diff = null;
    try {
      diff = await api.snapshotDiff(slug, snapshot.id, "current");
    } catch (err) {
      toast.error(err?.message || t("对比快照失败"));
      selectedId = null;
    } finally {
      diffLoading = false;
    }
  }

  async function restoreSnapshot(snapshot) {
    if (restoring) return;
    restoring = true;
    try {
      await api.restoreSnapshot(slug, snapshot.id);
      toast.success(t("已恢复到「{label}」", { label: snapshot.label || t("快照") }));
      open = false;
      onRestored?.();
      onClose?.();
    } catch (err) {
      toast.error(err?.message || t("恢复快照失败"));
    } finally {
      restoring = false;
    }
  }
</script>

<Dialog.Root {open} onOpenChange={(next) => { if (!next) onClose?.(); }}>
  <Dialog.Portal>
    <Dialog.Overlay class="modal-overlay" />
    <Dialog.Content class="modal-card history-modal">
      <div class="modal-scroll">
      <div class="modal-head">
        <div>
          <Dialog.Title class="modal-title"><History size={18} strokeWidth={2} /> {t("历史版本")}</Dialog.Title>
          <Dialog.Description class="modal-desc">
            {t("自动快照每 5 分钟最多保存一次（内容有变化时），也可以手动保存；恢复后所有在线协作者会重新载入文档。")}
          </Dialog.Description>
        </div>
        <Dialog.Close class="icon-btn" aria-label={t("关闭历史版本")}>
          <X size={17} strokeWidth={2} />
        </Dialog.Close>
      </div>

      <div class="history-body">
        <section class="history-section">
          <form class="history-snapshot-form" onsubmit={createSnapshot}>
            <input
              class="me-input"
              type="text"
              maxlength="120"
              placeholder={t("快照备注（可选）")}
              value={label}
              oninput={(event) => (label = event.currentTarget.value)}
            />
            <button class="btn btn-ink btn-sm" type="submit" disabled={creating}>
              <Save size={14} strokeWidth={2} /> {creating ? t("保存中…") : t("保存当前快照")}
            </button>
          </form>

          {#if loading}
            <p class="history-empty">{t("正在加载快照…")}</p>
          {:else if snapshots.length === 0}
            <p class="history-empty">{t("还没有快照。编辑文档并等待自动保存，或手动保存一个快照。")}</p>
          {:else}
            <ul class="history-list">
              {#each snapshots as snapshot (snapshot.id)}
                <li class={["history-item", { active: selectedId === snapshot.id }]}>
                  <button class="history-item-main" type="button" onclick={() => selectSnapshot(snapshot)}>
                    <span class="history-item-title">
                      {snapshot.label || (snapshot.kind === "auto" ? t("自动快照") : t("手动快照"))}
                      <span class="history-kind">{snapshot.kind === "auto" ? t("自动") : t("手动")}</span>
                    </span>
                    <span class="history-item-meta">
                      <Clock size={12} strokeWidth={2} /> {t("{time} · {count} 字符", { time: formatTime(snapshot.createdAt), count: snapshot.chars })}
                    </span>
                    {#if snapshot.preview}
                      <span class="history-preview">{snapshot.preview}</span>
                    {/if}
                  </button>
                  <button
                    class="btn btn-ghost btn-sm"
                    type="button"
                    disabled={restoring}
                    onclick={() => restoreSnapshot(snapshot)}
                    title={t("用这个快照替换当前文档")}
                  >
                    <RotateCcw size={14} strokeWidth={2} /> {t("恢复")}
                  </button>
                </li>
              {/each}
            </ul>
          {/if}
        </section>

        {#if selectedId !== null}
          <section class="history-section history-diff-section">
            <h3 class="settings-heading">{t("与当前版本的差异")}</h3>
            {#if diffLoading}
              <p class="history-empty">{t("正在计算差异…")}</p>
            {:else if diff}
              <p class="history-diff-meta">
                {t("「{from}」 → 「{to}」 ·", {
                  from: diff.from?.label || t("快照"),
                  to: diff.to?.label || t("当前版本"),
                })}
                <span class="diff-add">+{diff.additions}</span>
                <span class="diff-del">-{diff.deletions}</span>
              </p>
              <div class="history-diff" role="region" aria-label={t("快照差异")}>
                {#each diff.lines || [] as line, index (`${index}-${line.op}`)}
                  <div class={["diff-line", `diff-${line.op}`]}>
                    <span class="diff-sign">{line.op === "add" ? "+" : line.op === "del" ? "-" : " "}</span>
                    <span class="diff-text">{line.text || " "}</span>
                  </div>
                {/each}
              </div>
            {/if}
          </section>
        {/if}

        <section class="history-section">
          <h3 class="settings-heading">{t("操作时间线")}</h3>
          {#if logs.length === 0}
            <p class="history-empty">{t("还没有操作记录。")}</p>
          {:else}
            <ul class="history-timeline">
              {#each logs.slice(0, 30) as item (item.id)}
                <li class={item.severity}>
                  <span class="timeline-dot" aria-hidden="true"></span>
                  <div>
                    <strong>{logLabel(item.event)}</strong>
                    <span class="history-item-meta">
                      {item.actor || t("匿名")} · {formatTime(item.ts)}
                      {#if item.detail} · {item.detail}{/if}
                    </span>
                  </div>
                </li>
              {/each}
            </ul>
          {/if}
        </section>
      </div>
      </div>
    </Dialog.Content>
  </Dialog.Portal>
</Dialog.Root>
