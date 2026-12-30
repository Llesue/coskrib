<script>
  import { MessageSquare, Send, Trash2, X } from "lucide-svelte";
  import { api, ApiError } from "../lib/api.js";
  import { anonColor, anonInitials, anonNumberFromName } from "../lib/format.js";
  import { toast } from "../lib/toast.svelte.js";
  import { t, dateLocale } from "../lib/i18n.svelte.js";

  let { open = false, slug, article, refreshTick = 0, onClose, onCount, onChanged } = $props();

  let comments = $state([]);
  let loading = $state(false);
  let error = $state("");
  let canComment = $state(false);
  let body = $state("");
  let quote = $state("");
  let submitting = $state(false);

  $effect(() => {
    if (!open || refreshTick < 0) return;
    load();
  });

  async function load() {
    loading = true;
    error = "";
    try {
      const result = await api.comments(slug);
      comments = result.comments || [];
      canComment = !!result.canComment;
      onCount?.(comments.length);
    } catch (err) {
      if (err instanceof ApiError && err.code === "banned") {
        error = t("你已被移出这篇文章");
      } else if (err instanceof ApiError && (err.code === "password_required" || err.code === "identity_required")) {
        error = t("访问权限已变化，请刷新页面");
      } else {
        error = err?.message || t("加载评论失败");
      }
    } finally {
      loading = false;
    }
  }

  function authorName(comment) {
    return comment?.author?.nickname || comment?.author?.anonName || "Anon";
  }

  function formatTime(ts) {
    try {
      return new Date(ts * 1000).toLocaleString(dateLocale(), { hour12: false });
    } catch {
      return String(ts);
    }
  }

  async function submit(event) {
    event.preventDefault();
    const text = body.trim();
    if (!text || submitting) return;
    submitting = true;
    try {
      await api.createComment(slug, text, quote.trim());
      body = "";
      quote = "";
      toast.success(t("评论已发布"));
      await load();
    } catch (err) {
      if (err instanceof ApiError && err.code === "read_only") {
        toast.error(t("当前权限只能查看，不能发表评论"));
      } else {
        toast.error(err?.message || t("发表评论失败"));
      }
    } finally {
      submitting = false;
    }
  }


  async function remove(comment) {
    try {
      await api.deleteComment(slug, comment.id);
      comments = comments.filter((item) => item.id !== comment.id);
      onCount?.(comments.length);
      onChanged?.();
      toast.success(t("评论已删除"));
    } catch (err) {
      toast.error(err?.message || t("删除评论失败"));
    }
  }
</script>

{#if open}
  <div class="comments-backdrop" role="presentation" onclick={(event) => { if (event.target === event.currentTarget) onClose?.(); }}>
    <div class="comments-panel" role="dialog" tabindex="-1" aria-label={t("评论")} aria-modal="true">
      <header class="comments-head">
        <div class="comments-title">
          <MessageSquare size={17} strokeWidth={2} />
          <h2>{t("评论")}</h2>
          <span class="comments-count">{comments.length}</span>
        </div>
        <button class="icon-btn" type="button" aria-label={t("关闭评论")} onclick={onClose}>
          <X size={17} strokeWidth={2} />
        </button>
      </header>

      <div class="comments-body">
        {#if loading}
          <p class="comments-empty">{t("正在加载评论…")}</p>
        {:else if error}
          <p class="form-error" role="alert">{error}</p>
        {:else if comments.length === 0}
          <p class="comments-empty">{canComment ? t("还没有评论。写下第一条吧。") : t("还没有评论。")}</p>
        {:else}
          <ul class="comments-list">
            {#each comments as comment (comment.id)}
              {@const commentAnonName = comment.author?.anonName || authorName(comment)}
              <li class="comment-item">
                <div class="comment-head">
                  <span
                    class="comment-avatar"
                    style:background-color={anonColor(anonNumberFromName(commentAnonName))}
                    aria-hidden="true"
                  >
                    {#if comment.author?.avatarUrl}
                      <img src={comment.author.avatarUrl} alt="" />
                    {:else}
                      {anonInitials(commentAnonName)}
                    {/if}
                  </span>
                  <div class="comment-meta">
                    <strong>{authorName(comment)}</strong>
                    <span>{formatTime(comment.createdAt)}</span>
                  </div>
                  {#if comment.canDelete}
                    <button
                      class="icon-btn comment-delete"
                      type="button"
                      aria-label={t("删除评论")}
                      title={t("删除评论")}
                      onclick={() => remove(comment)}
                    >
                      <Trash2 size={14} strokeWidth={2} />
                    </button>
                  {/if}
                </div>
                {#if comment.quote}
                  <blockquote class="comment-quote">{comment.quote}</blockquote>
                {/if}
                <p class="comment-text">{comment.body}</p>
              </li>
            {/each}
          </ul>
        {/if}
      </div>

      <footer class="comments-composer">
        {#if canComment}
          <form onsubmit={submit}>
            {#if quote.trim()}
              <div class="comment-quote-preview">
                <span>{t("引用：{quote}", { quote })}</span>
                <button type="button" class="comment-action" onclick={() => (quote = "")}>{t("清除")}</button>
              </div>
            {/if}
            <textarea
              class="comments-input"
              rows="3"
              maxlength="2000"
              placeholder={t("以 {role} 身份发表评论…", { role: article?.role === "comment" ? t("评论访客") : t("成员", undefined, "role") })}
              value={body}
              oninput={(event) => (body = event.currentTarget.value)}
              onkeydown={(event) => {
                if ((event.ctrlKey || event.metaKey) && event.key === "Enter") {
                  submit(event);
                }
              }}
            ></textarea>
            <div class="comments-compose-row">
              <span class="comments-hint">{t("Ctrl/⌘ + Enter 发送")}</span>
              <button class="btn btn-ink btn-sm" type="submit" disabled={submitting || !body.trim()}>
                <Send size={14} strokeWidth={2} /> {submitting ? t("发送中…") : t("发表评论")}
              </button>
            </div>
          </form>
        {:else}
          <p class="comments-hint">
            {article?.role === "owner" || article?.role === "editor"
              ? t("加载中…")
              : t("当前分享链接仅支持查看，不能发表评论。")}
          </p>
        {/if}
      </footer>
    </div>
  </div>
{/if}
