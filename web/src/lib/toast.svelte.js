export const toasts = $state([]);
let nextId = 1;

export function dismissToast(id) {
  const index = toasts.findIndex((item) => item.id === id);
  if (index !== -1) toasts.splice(index, 1);
}

export function pushToast(kind, message, duration = 3600) {
  const id = nextId;
  nextId += 1;
  toasts.push({ id, kind, message });
  if (toasts.length > 4) toasts.shift();
  setTimeout(() => dismissToast(id), duration);
}

export const toast = {
  info(message) {
    pushToast("info", message);
  },
  success(message) {
    pushToast("success", message);
  },
  error(message) {
    pushToast("error", message, 5200);
  },
};
