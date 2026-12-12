(() => {
  'use strict';

  const IPC_TOKEN = '__IPC_TOKEN__';
  const SERVICE_ID = 'zalo';

  const nativeStringify = JSON.stringify;
  const nativePostMessage = (() => {
    try {
      if (
        window.webkit &&
        window.webkit.messageHandlers &&
        window.webkit.messageHandlers.ipc &&
        typeof window.webkit.messageHandlers.ipc.postMessage === 'function'
      ) {
        return window.webkit.messageHandlers.ipc.postMessage.bind(
          window.webkit.messageHandlers.ipc
        );
      }
      if (window.ipc && typeof window.ipc.postMessage === 'function') {
        return window.ipc.postMessage.bind(window.ipc);
      }
    } catch {}
    return null;
  })();

  function sendIpc(payload) {
    if (!nativePostMessage) return;
    try {
      nativePostMessage(nativeStringify({ token: IPC_TOKEN, service: SERVICE_ID, ...payload }));
    } catch {}
  }

  function isTrustedZaloHost(hostname) {
    const host = (hostname || '').toLowerCase();
    return (
      host === 'zalo.me' ||
      host.endsWith('.zalo.me') ||
      host === 'zaloapp.com' ||
      host.endsWith('.zaloapp.com') ||
      host === 'zalo.cloud' ||
      host.endsWith('.zalo.cloud')
    );
  }

  function isZaloInfraHost(hostname) {
    const host = (hostname || '').toLowerCase();
    return (
      host === 'zadn.vn' ||
      host.endsWith('.zadn.vn') ||
      host === 'zdn.vn' ||
      host.endsWith('.zdn.vn')
    );
  }

  if (
    (window.location.protocol !== 'https:' && window.location.protocol !== 'http:') ||
    !isTrustedZaloHost(window.location.hostname)
  ) {
    return;
  }

  // Document-start media pipeline optimization:
  // 1) Decode images off the main thread before src assignment (`decoding="async"`).
  // 2) Default <video> to `preload="metadata"` and pause off-screen non-WebRTC videos/GIFs.
  const offscreenVideoObserver =
    typeof IntersectionObserver === 'function'
      ? new IntersectionObserver(
          (entries) => {
            for (let i = 0; i < entries.length; i += 1) {
              const entry = entries[i];
              const video = entry.target;
              if (!(video instanceof HTMLVideoElement)) continue;
              if (video.srcObject) continue;
              if (
                document.pictureInPictureElement === video ||
                video.webkitPresentationMode === 'picture-in-picture'
              ) {
                continue;
              }
              if (!entry.isIntersecting) {
                if (!video.paused) {
                  video.dataset.chathubAutoPaused = video.loop && video.muted ? 'gif' : 'video';
                  try {
                    video.pause();
                  } catch {}
                }
              } else if (
                video.dataset.chathubAutoPaused === 'gif' &&
                video.loop &&
                video.muted
              ) {
                delete video.dataset.chathubAutoPaused;
                try {
                  const p = video.play();
                  if (p && typeof p.catch === 'function') p.catch(() => {});
                } catch {}
              }
            }
          },
          { rootMargin: '200px 0px' }
        )
      : null;

  function installMediaOptimizations() {
    const origCreateElement = Document.prototype.createElement;
    if (!origCreateElement || origCreateElement.__chathubPatched) return;

    function patchedCreateElement(tagName, options) {
      const el = origCreateElement.apply(this, arguments);
      if (typeof tagName === 'string') {
        const lower = tagName.toLowerCase();
        if (lower === 'img') {
          try {
            el.decoding = 'async';
          } catch {}
        } else if (lower === 'video') {
          try {
            if (!el.getAttribute('preload')) {
              el.preload = 'metadata';
            }
            if (offscreenVideoObserver) {
              requestAnimationFrame(() => {
                if (el.isConnected && !el.srcObject) {
                  offscreenVideoObserver.observe(el);
                }
              });
            }
          } catch {}
        }
      }
      return el;
    }

    patchedCreateElement.__chathubPatched = true;
    try {
      Document.prototype.createElement = patchedCreateElement;
    } catch {}
  }

  installMediaOptimizations();

  // Keep Zalo Web's heartbeat active when the user switches to Messenger or hides the
  // window, preventing false "không sử dụng Zalo quá lâu" session locks.
  try {
    Object.defineProperty(Document.prototype, 'hidden', {
      get: () => false,
      configurable: true,
    });
    Object.defineProperty(Document.prototype, 'visibilityState', {
      get: () => 'visible',
      configurable: true,
    });
  } catch {}

  document.addEventListener(
    'visibilitychange',
    (event) => {
      event.stopImmediatePropagation();
    },
    true
  );

  let isTabActiveInApp = true;
  let autoActivateTimestamps = [];

  const ZALO_MODAL_SELECTOR =
    '.zl-modal, .z-modal, [role="dialog"], [role="alertdialog"], [class*="modal" i], [class*="dialog" i], [class*="overlay" i], [class*="popup" i], [class*="backdrop" i]';
  const ZALO_MODAL_HINT_RE = /modal|dialog|overlay|popup|backdrop|activate|portal/i;

  function textMatchesSessionLockModal(txt) {
    return (
      /một\s+tab\s+khác/i.test(txt) ||
      /không\s+sử\s+dụng\s+zalo\s+quá\s+lâu/i.test(txt) ||
      /nhấn\s+kích\s+hoạt/i.test(txt) ||
      /another\s+tab/i.test(txt)
    );
  }

  function findActivateButtonInContainer(container) {
    if (!container || !container.isConnected) return null;
    const buttons = container.querySelectorAll('button, [role="button"], .z--btn--fill--primary');
    for (const btn of buttons) {
      const label = (btn.textContent || '').trim();
      if (!/^(kích hoạt|activate)$/i.test(label)) continue;
      const rect = btn.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) continue;
      if (textMatchesSessionLockModal(container.textContent || '')) {
        return btn;
      }
    }
    return null;
  }

  function findZaloActivateButton(allowFullFallback, extraContainers) {
    if (!document.body) return null;

    // Fast path O(1): inspect newly-added modal/portal nodes first, then known modal selectors.
    if (extraContainers && extraContainers.length > 0) {
      for (const container of extraContainers) {
        const hit = findActivateButtonInContainer(container);
        if (hit) return hit;
      }
    }

    const modals = document.querySelectorAll(ZALO_MODAL_SELECTOR);
    for (const modal of modals) {
      const hit = findActivateButtonInContainer(modal);
      if (hit) return hit;
    }

    if (!allowFullFallback) {
      return null;
    }

    // Fallback (only on explicit tab activation / load): catch modals mounted with obfuscated classes.
    const buttons = document.querySelectorAll('button, [role="button"], .z--btn--fill--primary');
    for (const btn of buttons) {
      const label = (btn.textContent || '').trim();
      if (!/^(kích hoạt|activate)$/i.test(label)) continue;
      const rect = btn.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) continue;

      let container = btn.parentElement;
      for (let depth = 0; depth < 6 && container; depth += 1) {
        if (textMatchesSessionLockModal(container.textContent || '')) {
          return btn;
        }
        container = container.parentElement;
      }
    }
    return null;
  }

  function tryAutoActivateZalo(allowFullFallback, extraContainers) {
    if (!isTabActiveInApp) return false;
    const btn = findZaloActivateButton(Boolean(allowFullFallback), extraContainers);
    if (!btn) return false;

    const now = Date.now();
    autoActivateTimestamps = autoActivateTimestamps.filter((ts) => now - ts < 30000);
    // Rate-limit to avoid ping-pong loops if the user intentionally keeps chat.zalo.me open in another browser.
    if (autoActivateTimestamps.length >= 2) return false;
    const lastTs = autoActivateTimestamps[autoActivateTimestamps.length - 1] || 0;
    if (now - lastTs < 3000) return false;

    autoActivateTimestamps.push(now);
    try {
      btn.click();
      return true;
    } catch {
      return false;
    }
  }

  function injectZaloPolishStyle() {
    const STYLE_ID = 'chathub-zalo-polish-style';
    if (document.getElementById(STYLE_ID)) return;
    const target = document.head || document.documentElement;
    if (!target) return;
    const style = document.createElement('style');
    style.id = STYLE_ID;
    style.textContent = `
      html,
      body {
        overflow: hidden !important;
        scrollbar-width: none !important;
      }
      .chat-item,
      [id^="bb_msg_id_"] {
        contain: style;
      }
      div,
      main,
      nav,
      aside,
      section,
      ul {
        scrollbar-width: thin;
        scrollbar-color: rgba(0, 0, 0, 0.22) transparent;
      }
      @media (prefers-color-scheme: dark) {
        div,
        main,
        nav,
        aside,
        section,
        ul {
          scrollbar-color: rgba(255, 255, 255, 0.24) transparent;
        }
      }
    `;
    target.appendChild(style);
  }

  window.__chathubToggleInfoPanel = () => {
    const selectors = [
      '[data-id="btn_Chat_ToggleInfo"]',
      '[data-translate-title*="INFO" i]',
      '[title*="Thông tin hội thoại" i]',
      '[title*="Conversation info" i]',
      '[aria-label*="Thông tin hội thoại" i]',
    ];
    for (const sel of selectors) {
      const el = document.querySelector(sel);
      if (el) {
        try {
          el.click();
          return true;
        } catch {}
      }
    }
    return false;
  };

  window.__chathubSetActive = (active) => {
    isTabActiveInApp = Boolean(active);
    if (isTabActiveInApp) {
      setTimeout(() => tryAutoActivateZalo(true), 60);
      setTimeout(() => tryAutoActivateZalo(true), 400);
    }
  };

  let lastSentUnreadCount = -1;

  function parseTitleUnread(title) {
    const m = /^\s*\((\d+)(\+)?\)/.exec(title || '');
    if (!m) return null;
    const n = parseInt(m[1], 10);
    if (!Number.isFinite(n) || n < 0) return null;
    return m[2] ? Math.max(n, 100) : n;
  }

  function readZaloUnreadCount() {
    // Zalo Web puts exact Zalo-only unread counts in document.title, e.g. "(3) Zalo".
    const fromTitle = parseTitleUnread(document.title);
    if (fromTitle !== null) {
      return fromTitle;
    }

    // Fallback: inspect primary Messages tab badge in Zalo Web left nav if present.
    const selectors = [
      '[data-id="div_Main_TabMsg"] .z-noti-badge',
      '[data-id="div_Main_TabMsg"] [class*="badge"]',
      '[data-translate-title="STR_TAB_MESSAGE"] [class*="badge"]',
    ];
    for (const sel of selectors) {
      const el = document.querySelector(sel);
      if (!el) continue;
      const txt = (el.textContent || '').trim();
      const m = /^(\d{1,3})\+?$/.exec(txt);
      if (m) {
        const n = parseInt(m[1], 10);
        if (Number.isFinite(n) && n > 0) return n;
      }
    }

    return 0;
  }

  function syncUnreadCount() {
    const count = readZaloUnreadCount();
    if (count === lastSentUnreadCount) return;
    lastSentUnreadCount = count;
    sendIpc({ action: 'unread_count', count });
  }

  function notifyConnectionState() {
    sendIpc({ action: 'connection_state', online: navigator.onLine !== false });
  }

  // Auto-dismiss Zalo Web's "Sử dụng Zalo PC ... Tải ngay" top nag banner so
  // the workspace feels native and reclaims vertical height cleanly via Zalo's own close handler.
  let nagDismissAttempts = 0;
  function dismissZaloPcDownloadBanner() {
    if (!document.body || nagDismissAttempts >= 12) return;
    nagDismissAttempts += 1;

    const vw = window.innerWidth;
    const candidates = document.querySelectorAll('div, header, section');
    const limit = Math.min(candidates.length, 260);
    for (let i = 0; i < limit; i += 1) {
      const el = candidates[i];
      const rect = el.getBoundingClientRect();
      if (rect.top > 8 || rect.height < 24 || rect.height > 64 || rect.width < vw * 0.65) {
        continue;
      }
      const txt = (el.textContent || '').trim();
      if (!txt || txt.length > 260) continue;
      const isZaloPcNag =
        /zalo\s*pc/i.test(txt) &&
        (/tải\s*ngay/i.test(txt) || /download/i.test(txt) || /lưu\s*trữ/i.test(txt));
      if (!isZaloPcNag) continue;

      // Prefer clicking Zalo's native close button inside the banner so React recalculates layout.
      const closeTargets = el.querySelectorAll('button, [role="button"], i, span, div, svg');
      let clicked = false;
      for (const c of closeTargets) {
        const cr = c.getBoundingClientRect();
        if (
          cr.width >= 10 &&
          cr.width <= 42 &&
          cr.height >= 10 &&
          cr.height <= 42 &&
          cr.right >= rect.right - 48
        ) {
          try {
            c.click();
            clicked = true;
            break;
          } catch {}
        }
      }
      if (!clicked) {
        el.style.setProperty('display', 'none', 'important');
      }
      return;
    }
  }

  // Open non-Zalo links clicked inside chats in the user's default browser.
  document.addEventListener(
    'click',
    (event) => {
      const target = event.target instanceof Element ? event.target.closest('a[href]') : null;
      if (!target) return;
      const href = target.getAttribute('href');
      if (!href || href.startsWith('#')) return;

      let parsed;
      try {
        parsed = new URL(href, window.location.href);
      } catch {
        return;
      }

      if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
        return;
      }

      if (isTrustedZaloHost(parsed.hostname) || isZaloInfraHost(parsed.hostname)) {
        return;
      }

      event.preventDefault();
      event.stopPropagation();
      event.stopImmediatePropagation();
      sendIpc({ action: 'open_external', url: parsed.toString() });
    },
    true
  );

  let titleObserverAttached = false;

  function observeTitle() {
    if (titleObserverAttached) return;
    const titleEl = document.querySelector('title');
    const target = titleEl || document.head || document.documentElement;
    if (!target) return;
    titleObserverAttached = true;
    const titleObserver = new MutationObserver(syncUnreadCount);
    titleObserver.observe(target, {
      childList: true,
      subtree: !titleEl,
      characterData: true,
    });
  }

  let modalObserver = null;
  const observedModalHosts = new WeakSet();
  let activateDebounceTimer = null;
  const pendingModalContainers = new Set();

  function nodeMayBeModal(node) {
    if (!(node instanceof Element)) return false;
    if (node.parentElement === document.body) return true;
    const role = node.getAttribute('role') || '';
    if (role === 'dialog' || role === 'alertdialog') return true;
    const cls = typeof node.className === 'string' ? node.className : '';
    const id = node.id || '';
    if (ZALO_MODAL_HINT_RE.test(cls) || ZALO_MODAL_HINT_RE.test(id)) return true;
    const firstChild = node.firstElementChild;
    if (firstChild) {
      const childRole = firstChild.getAttribute('role') || '';
      const childCls = typeof firstChild.className === 'string' ? firstChild.className : '';
      if (
        childRole === 'dialog' ||
        childRole === 'alertdialog' ||
        ZALO_MODAL_HINT_RE.test(childCls)
      ) {
        return true;
      }
    }
    return false;
  }

  function collectModalCandidates(mutations, outSet) {
    let found = false;
    for (const m of mutations) {
      if (!m.addedNodes || m.addedNodes.length === 0) continue;
      for (const node of m.addedNodes) {
        if (nodeMayBeModal(node)) {
          found = true;
          if (outSet.size < 4) {
            outSet.add(node);
          }
        }
      }
    }
    return found;
  }

  function isPortalOrModalContainer(el) {
    if (!(el instanceof Element)) return false;
    const role = el.getAttribute('role') || '';
    if (role === 'dialog' || role === 'alertdialog') return true;
    const cls = typeof el.className === 'string' ? el.className : '';
    const id = el.id || '';
    return ZALO_MODAL_HINT_RE.test(cls) || ZALO_MODAL_HINT_RE.test(id);
  }

  function observeModalHost(hostEl) {
    if (!hostEl || !modalObserver || observedModalHosts.has(hostEl)) return;
    observedModalHosts.add(hostEl);
    // Shallow childList observation ONLY (subtree: false) -> ZERO WebKit C++ MutationRecord
    // allocations when loading or scrolling thousands of Zalo chat messages.
    modalObserver.observe(hostEl, { childList: true, subtree: false });
  }

  function observeModalHostAndPortals(hostEl) {
    if (!hostEl) return;
    observeModalHost(hostEl);
    const children = hostEl.children;
    for (let i = 0; i < children.length; i += 1) {
      const child = children[i];
      if (isPortalOrModalContainer(child)) {
        observeModalHost(child);
      }
    }
  }

  function observeActivateModal() {
    if (!document.body) return;
    if (!modalObserver) {
      modalObserver = new MutationObserver((mutations) => {
        for (const m of mutations) {
          if (!m.addedNodes) continue;
          for (const node of m.addedNodes) {
            if (isPortalOrModalContainer(node)) {
              observeModalHost(node);
            }
          }
        }
        if (!isTabActiveInApp) return;
        if (!collectModalCandidates(mutations, pendingModalContainers)) return;
        if (activateDebounceTimer) return;
        activateDebounceTimer = setTimeout(() => {
          activateDebounceTimer = null;
          const snapshot = Array.from(pendingModalContainers);
          pendingModalContainers.clear();
          tryAutoActivateZalo(false, snapshot);
        }, 200);
      });
    }
    observeModalHostAndPortals(document.body);
    observeModalHostAndPortals(document.getElementById('app'));
    observeModalHostAndPortals(document.getElementById('root'));
  }

  function scheduleUnreadPoll() {
    const delay = isTabActiveInApp ? 6000 : 10000;
    setTimeout(() => {
      syncUnreadCount();
      scheduleUnreadPoll();
    }, delay);
  }

  injectZaloPolishStyle();

  window.addEventListener('online', notifyConnectionState);
  window.addEventListener('offline', notifyConnectionState);
  window.addEventListener('load', () => {
    injectZaloPolishStyle();
    syncUnreadCount();
    notifyConnectionState();
    observeTitle();
    observeActivateModal();
    tryAutoActivateZalo(true);
    dismissZaloPcDownloadBanner();
    setTimeout(dismissZaloPcDownloadBanner, 800);
    setTimeout(dismissZaloPcDownloadBanner, 2200);
  });

  if (document.readyState !== 'loading') {
    syncUnreadCount();
    notifyConnectionState();
    observeTitle();
    observeActivateModal();
    tryAutoActivateZalo(true);
    dismissZaloPcDownloadBanner();
  } else {
    window.addEventListener(
      'DOMContentLoaded',
      () => {
        syncUnreadCount();
        notifyConnectionState();
        observeTitle();
        observeActivateModal();
        tryAutoActivateZalo(true);
        dismissZaloPcDownloadBanner();
      },
      { once: true }
    );
  }

  scheduleUnreadPoll();
})();
