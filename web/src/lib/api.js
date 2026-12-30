import { t, translateApiError } from "./i18n-core.js";

export class ApiError extends Error {
  constructor(status, code, message, retryAfterSecs) {
    super(message);
    this.name = "ApiError";
    this.status = status;
    this.code = code;
    this.retryAfterSecs = retryAfterSecs;
  }
}

async function errorFromResponse(response) {
  let code = "request_failed";
  let message = t("请求失败（{status}）", { status: response.status });
  let retryAfterSecs;
  try {
    const data = await response.json();
    if (typeof data.error === "string") code = data.error;
    if (typeof data.message === "string") message = translateApiError(code, data.message);
    if (typeof data.retryAfterSecs === "number") retryAfterSecs = data.retryAfterSecs;
  } catch {
    if (response.status === 413) {
      code = "payload_too_large";
      message = t("内容太大了，服务器拒绝了这次请求");
    }
  }
  return new ApiError(response.status, code, message, retryAfterSecs);
}

async function request(path, { method = "GET", body, formData, keepalive = false } = {}) {
  const headers = { Accept: "application/json" };
  let payload;
  if (formData) {
    payload = formData;
  } else if (body !== undefined) {
    headers["Content-Type"] = "application/json";
    payload = JSON.stringify(body);
  }

  let response;
  try {
    response = await fetch(path, {
      method,
      headers,
      body: payload,
      credentials: "same-origin",
      keepalive,
    });
  } catch {
    throw new ApiError(0, "network_error", t("连接不上服务器，请检查网络后重试"));
  }

  if (!response.ok) throw await errorFromResponse(response);
  if (response.status === 204) return undefined;
  const contentType = response.headers.get("content-type") ?? "";
  if (contentType.includes("application/json")) return response.json();
  return response.text();
}

const enc = encodeURIComponent;

export function isAuthOrGateError(error) {
  return (
    error instanceof ApiError &&
    (error.code === "password_required" ||
      error.code === "identity_required" ||
      error.code === "read_only")
  );
}

export function isPasswordError(error) {
  return error instanceof ApiError && error.code === "password_required";
}

export const api = {
  identify(fingerprint) {
    return request("/api/identity", { method: "POST", body: { fingerprint } });
  },

  fetchArticle(slug) {
    return request(`/api/articles/${enc(slug)}`);
  },

  saveSnapshot(slug, payload, { keepalive = false } = {}) {
    return request(`/api/articles/${enc(slug)}/snapshot`, {
      method: "POST",
      body: payload,
      keepalive,
    });
  },

  createArticle(input) {
    return request("/api/articles", { method: "POST", body: input });
  },

  claimArticle(slug) {
    return request(`/api/articles/${enc(slug)}/claim`, { method: "POST", body: {} });
  },

  unlockArticle(slug, pin) {
    return request(`/api/articles/${enc(slug)}/unlock`, { method: "POST", body: { pin } });
  },

  patchArticle(slug, patch) {
    return request(`/api/articles/${enc(slug)}`, { method: "PATCH", body: patch });
  },

  deleteArticle(slug, confirm) {
    return request(`/api/articles/${enc(slug)}`, { method: "DELETE", body: { confirm } });
  },

  uploadAttachment(slug, file) {
    const form = new FormData();
    form.append("file", file, file.name || "image");
    return request(`/api/articles/${enc(slug)}/attachments`, {
      method: "POST",
      formData: form,
    });
  },

  deleteAttachment(slug, attachmentId) {
    return request(`/api/articles/${enc(slug)}/attachments/${enc(attachmentId)}`, {
      method: "DELETE",
    });
  },

  exportUrl(slug, format, lang = "zh") {
    return `/api/articles/${enc(slug)}/export?format=${format}&lang=${lang === "en" ? "en" : "zh"}`;
  },

  ownerLogs(slug) {
    return request(`/api/articles/${enc(slug)}/logs`);
  },

  siteInfo() {
    return request("/api/site");
  },

  adminLogin(token) {
    return request("/api/admin/login", { method: "POST", body: { token } });
  },

  adminLogout() {
    return request("/api/admin/logout", { method: "POST", body: {} });
  },

  adminOverview() {
    return request("/api/admin/overview");
  },

  adminLogs({ limit = 100, offset = 0, event = "", severity = "", query = "" } = {}) {
    const params = new URLSearchParams({ limit: String(limit), offset: String(offset) });
    if (event) params.set("event", event);
    if (severity) params.set("severity", severity);
    if (query) params.set("query", query);
    return request(`/api/admin/logs?${params.toString()}`);
  },

  adminSettings() {
    return request("/api/admin/settings");
  },

  adminPatchSettings(patch) {
    return request("/api/admin/settings", { method: "PATCH", body: patch });
  },

  adminArticles({ query = "", status = "active", limit = 50, offset = 0 } = {}) {
    const params = new URLSearchParams({
      status,
      limit: String(limit),
      offset: String(offset),
    });
    if (query) params.set("query", query);
    return request(`/api/admin/articles?${params.toString()}`);
  },

  adminDeleteArticle(slug, confirm) {
    return request(`/api/admin/articles/${enc(slug)}`, {
      method: "DELETE",
      body: { confirm },
    });
  },

  adminIdentities({ query = "", limit = 50, offset = 0 } = {}) {
    const params = new URLSearchParams({ limit: String(limit), offset: String(offset) });
    if (query) params.set("query", query);
    return request(`/api/admin/identities?${params.toString()}`);
  },

  adminTrash() {
    return request("/api/admin/trash");
  },

  adminRestoreTrash(slug) {
    return request(`/api/admin/trash/${enc(slug)}/restore`, { method: "POST", body: {} });
  },

  // ---- M3: profile, avatars, my articles, trash ----
  profile() {
    return request("/api/me/profile");
  },

  patchProfile(patch) {
    return request("/api/me/profile", { method: "PATCH", body: patch });
  },

  uploadAvatar(file) {
    const form = new FormData();
    form.append("file", file, file.name || "avatar");
    return request("/api/me/avatar", { method: "POST", formData: form });
  },

  myArticles() {
    return request("/api/me/articles");
  },

  patchMyArticle(slug, patch) {
    return request(`/api/me/articles/${enc(slug)}`, { method: "PATCH", body: patch });
  },

  myActivity() {
    return request("/api/me/activity");
  },

  myTrash() {
    return request("/api/me/trash");
  },

  restoreArticle(slug) {
    return request(`/api/articles/${enc(slug)}/restore`, { method: "POST", body: {} });
  },

  // ---- M3: members, edit requests ----
  members(slug) {
    return request(`/api/articles/${enc(slug)}/members`);
  },

  removeMember(slug, identityId) {
    return request(`/api/articles/${enc(slug)}/members/${enc(identityId)}`, { method: "DELETE" });
  },

  unbanMember(slug, identityId) {
    return request(`/api/articles/${enc(slug)}/bans/${enc(identityId)}`, { method: "DELETE" });
  },

  requestEdit(slug, message = "") {
    return request(`/api/articles/${enc(slug)}/request-edit`, { method: "POST", body: { message } });
  },

  requests(slug) {
    return request(`/api/articles/${enc(slug)}/requests`);
  },

  approveRequest(slug, identityId) {
    return request(`/api/articles/${enc(slug)}/requests/${enc(identityId)}/approve`, { method: "POST", body: {} });
  },

  rejectRequest(slug, identityId) {
    return request(`/api/articles/${enc(slug)}/requests/${enc(identityId)}/reject`, { method: "POST", body: {} });
  },

  // ---- M3: recovery, pairing, devices ----
  recoveryStatus(slug) {
    return request(`/api/articles/${enc(slug)}/recovery`);
  },

  generateRecovery(slug) {
    return request(`/api/articles/${enc(slug)}/recovery`, { method: "POST", body: {} });
  },

  recoverOwner(slug, code) {
    return request(`/api/articles/${enc(slug)}/recover`, { method: "POST", body: { code } });
  },

  createPair(slug, label = "") {
    return request(`/api/articles/${enc(slug)}/pair`, { method: "POST", body: { label } });
  },

  exchangePair(token) {
    return request("/api/pair", { method: "POST", body: { token } });
  },

  devices(slug) {
    return request(`/api/articles/${enc(slug)}/devices`);
  },

  revokeDevice(slug, deviceId) {
    return request(`/api/articles/${enc(slug)}/devices/${enc(deviceId)}`, { method: "DELETE" });
  },

  // ---- M3: share links, comments ----
  shares(slug) {
    return request(`/api/articles/${enc(slug)}/shares`);
  },

  createShare(slug, role, label = "") {
    return request(`/api/articles/${enc(slug)}/shares`, { method: "POST", body: { role, label } });
  },

  revokeShare(slug, shareId) {
    return request(`/api/articles/${enc(slug)}/shares/${enc(shareId)}`, { method: "DELETE" });
  },

  exchangeShare(token) {
    return request("/api/share", { method: "POST", body: { token } });
  },

  comments(slug) {
    return request(`/api/articles/${enc(slug)}/comments`);
  },

  createComment(slug, body, quote = "") {
    return request(`/api/articles/${enc(slug)}/comments`, { method: "POST", body: { body, quote } });
  },

  resolveComment(slug, commentId, resolved = true) {
    return request(`/api/articles/${enc(slug)}/comments/${enc(commentId)}/resolve`, {
      method: "POST",
      body: { resolved },
    });
  },

  deleteComment(slug, commentId) {
    return request(`/api/articles/${enc(slug)}/comments/${enc(commentId)}`, { method: "DELETE" });
  },

  // ---- M3: history, stats ----
  history(slug) {
    return request(`/api/articles/${enc(slug)}/history`);
  },

  createSnapshot(slug, label = "") {
    return request(`/api/articles/${enc(slug)}/history`, { method: "POST", body: { label } });
  },

  snapshotDiff(slug, snapshotId, against = "current") {
    return request(
      `/api/articles/${enc(slug)}/history/${enc(snapshotId)}/diff?against=${enc(against)}`,
    );
  },

  restoreSnapshot(slug, snapshotId) {
    return request(`/api/articles/${enc(slug)}/history/${enc(snapshotId)}/restore`, {
      method: "POST",
      body: {},
    });
  },

  stats(slug) {
    return request(`/api/articles/${enc(slug)}/stats`);
  },
};
