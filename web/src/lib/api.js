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
  let message = `请求失败（${response.status}）`;
  let retryAfterSecs;
  try {
    const data = await response.json();
    if (typeof data.error === "string") code = data.error;
    if (typeof data.message === "string") message = data.message;
    if (typeof data.retryAfterSecs === "number") retryAfterSecs = data.retryAfterSecs;
  } catch {
    if (response.status === 413) {
      code = "payload_too_large";
      message = "内容太大了，服务器拒绝了这次请求";
    }
  }
  return new ApiError(response.status, code, message, retryAfterSecs);
}

async function request(path, { method = "GET", body, formData } = {}) {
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
    });
  } catch {
    throw new ApiError(0, "network_error", "连接不上服务器，请检查网络后重试");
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

  exportUrl(slug, format) {
    return `/api/articles/${enc(slug)}/export?format=${format}`;
  },
};
