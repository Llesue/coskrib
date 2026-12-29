/**
 * Lightweight browser fingerprint used only to hand out a stable cosmetic
 * `AnonNNNN` name. It is not an authentication factor: ownership and private
 * document access rely on HttpOnly cookies and secrets held by the server.
 * The hash is computed locally so raw browser traits never leave the device.
 */

function mix32(input, seed) {
  let h1 = (0xdeadbeef ^ seed) >>> 0;
  let h2 = (0x41c6ce57 ^ seed) >>> 0;
  for (let i = 0; i < input.length; i += 1) {
    const code = input.charCodeAt(i);
    h1 = Math.imul(h1 ^ code, 2654435761);
    h2 = Math.imul(h2 ^ code, 1597334677);
  }
  h1 = Math.imul(h1 ^ (h1 >>> 16), 2246822507);
  h1 ^= Math.imul(h2 ^ (h2 >>> 13), 3266489909);
  h2 = Math.imul(h2 ^ (h2 >>> 16), 2246822507);
  h2 ^= Math.imul(h1 ^ (h1 >>> 13), 3266489909);
  return (h2 ^ h1) >>> 0;
}

export function hashFingerprintParts(parts) {
  const raw = parts.join("|");
  return [0x9e3779b9, 0x85ebca6b, 0xc2b2ae35, 0x27d4eb2f]
    .map((seed) => mix32(raw, seed).toString(16).padStart(8, "0"))
    .join("");
}

export function computeFingerprint() {
  const parts = [];
  const nav = navigator;

  parts.push(nav.userAgent ?? "");
  parts.push(nav.platform ?? "");
  parts.push(nav.language ?? "");
  parts.push((nav.languages ?? []).join(","));
  parts.push(String(nav.hardwareConcurrency ?? 0));
  parts.push(String(nav.deviceMemory ?? 0));
  parts.push(String(nav.maxTouchPoints ?? 0));

  try {
    const zone = Intl.DateTimeFormat().resolvedOptions().timeZone ?? "";
    parts.push(zone, String(new Date().getTimezoneOffset()));
  } catch {
    parts.push("no-intl");
  }

  parts.push(
    `${screen.width}x${screen.height}x${screen.colorDepth}`,
    `${screen.availWidth}x${screen.availHeight}`,
    String(window.devicePixelRatio ?? 1),
  );

  try {
    const canvas = document.createElement("canvas");
    canvas.width = 240;
    canvas.height = 64;
    const ctx = canvas.getContext("2d");
    if (ctx) {
      ctx.fillStyle = "#f6efe4";
      ctx.fillRect(0, 0, 240, 64);
      ctx.fillStyle = "#c7522f";
      ctx.font = "600 22px Georgia, serif";
      ctx.fillText("Writer / Anon", 10, 30);
      ctx.strokeStyle = "rgba(33, 28, 22, 0.65)";
      ctx.lineWidth = 2;
      ctx.beginPath();
      ctx.arc(200, 32, 17, 0, Math.PI * 1.5);
      ctx.stroke();
      ctx.fillStyle = "rgba(63, 107, 88, 0.7)";
      ctx.beginPath();
      ctx.arc(196, 28, 4, 0, Math.PI * 2);
      ctx.fill();
      parts.push(canvas.toDataURL());
    } else {
      parts.push("no-2d-context");
    }
  } catch {
    parts.push("canvas-error");
  }

  return hashFingerprintParts(parts);
}
