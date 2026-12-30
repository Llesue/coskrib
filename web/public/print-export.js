// External script so the print-friendly export page works under strict CSP
// (inline event handlers are blocked by script-src 'self').
document.addEventListener("click", (event) => {
  const target = event.target instanceof Element ? event.target.closest("[data-print-page]") : null;
  if (!target) return;
  event.preventDefault();
  window.print();
});
