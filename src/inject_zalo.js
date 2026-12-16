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
    window.location.protocol !== 'https:' ||
    !isTrustedZaloHost(window.location.hostname)
  ) {
    return;
  }

  // ---------------------------------------------------------------------------
  // Layer 1 Native Notification Bridge (Document-Start Web Notification Shim)
  // ---------------------------------------------------------------------------
  function isZaloActiveRowBg(bg) {
    if (!bg || bg === 'transparent' || bg === 'rgba(0, 0, 0, 0)') return false;
    // Light mode active tints
    if (/rgb\(\s*229\s*,\s*239\s*,\s*255\s*\)|rgb\(\s*232\s*,\s*243\s*,\s*255\s*\)/i.test(bg)) {
      return true;
    }
    // Dark mode active tints (blue-tinted slate or translucent Zalo blue)
    const m = /rgba?\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)(?:\s*,\s*([\d.]+))?\s*\)/i.exec(bg);
    if (!m) return false;
    const r = Number(m[1]);
    const g = Number(m[2]);
    const b = Number(m[3]);
    const a = m[4] !== undefined ? Number(m[4]) : 1;
    if (a <= 0.05) return false;
    if (b >= r + 12 && b >= g + 4 && r <= 75 && g <= 95 && b <= 150) {
      return true;
    }
    if (r <= 20 && g >= 90 && g <= 150 && b >= 220 && a >= 0.08 && a <= 0.45) {
      return true;
    }
    return false;
  }

  function findActiveZaloThreadMeta() {
    let id = '';
    let title = '';

    if (document.readyState === 'loading' || isZaloAuthScreen()) {
      return { id, title };
    }

    const headerSelectors = [
      '[data-id="lbl_ChatHeader_Title"]',
      '#header .header-title',
      '#messageViewContainer .header-title',
      '#header [class*="header-title" i]',
      '#header [class*="title" i]',
      '[class*="chat-header"] [class*="title"]',
      '.header-title',
      '#messageViewContainer header h1',
      '#messageViewContainer header h2',
    ];
    for (let i = 0; i < headerSelectors.length; i += 1) {
      const el = document.querySelector(headerSelectors[i]);
      if (!el) continue;
      const r = el.getBoundingClientRect();
      if (r.width <= 0 || r.height <= 0 || r.top < 0 || r.top > 140) continue;
      const txt = (el.textContent || '').replace(/\s+/g, ' ').trim();
      if (txt && txt.length <= 100) {
        title = txt;
        break;
      }
    }

    const root = document.getElementById('conversationListId') || findZaloConversationListRoot();
    if (root) {
      const rows = collectZaloConversationRows(root);
      const limit = Math.min(rows.length, 50);
      for (let i = 0; i < limit; i += 1) {
        const rowEl = rows[i].el;
        const cls = typeof rowEl.className === 'string' ? rowEl.className : '';
        const bg = window.getComputedStyle(rowEl).backgroundColor || '';
        const isActive =
          /\b(?:selected|active|is-selected|is-active|conv-selected)\b/i.test(cls) ||
          rowEl.getAttribute('aria-selected') === 'true' ||
          rowEl.getAttribute('data-active') === 'true' ||
          isZaloActiveRowBg(bg);
        if (isActive) {
          const info = extractZaloRowInfo(rowEl, rows[i].rect);
          if (info) {
            id = info.id;
            if (!title) {
              title = info.title;
            }
          }
          break;
        }
      }

      // If Dark Mode / custom theme masked the active row style, resolve canonical ID by title match
      if (!id && title) {
        const titleKey = normalizeZaloTitleKey(title);
        for (let i = 0; i < limit; i += 1) {
          const info = extractZaloRowInfo(rows[i].el, rows[i].rect);
          if (info && info.id && normalizeZaloTitleKey(info.title) === titleKey) {
            id = info.id;
            break;
          }
        }
      }
    }

    return { id, title };
  }

  function resolveZaloThreadIdFromNotification(title, options) {
    const opts = options && typeof options === 'object' ? options : {};
    const data = opts.data && typeof opts.data === 'object' ? opts.data : {};
    const directCandidates = [data.thread_id, data.threadId, data.convId, data.conversationId];
    for (let i = 0; i < directCandidates.length; i += 1) {
      const raw = directCandidates[i];
      if (typeof raw === 'string' && raw.trim()) {
        return raw.trim();
      }
    }

    if (document.readyState === 'loading' || isZaloAuthScreen()) {
      return '';
    }

    const titleKey = normalizeZaloTitleKey(title);
    if (!titleKey) return '';

    const root = document.getElementById('conversationListId') || findZaloConversationListRoot();
    if (!root) return '';
    const rows = collectZaloConversationRows(root);
    const limit = Math.min(rows.length, 30);
    for (let i = 0; i < limit; i += 1) {
      const info = extractZaloRowInfo(rows[i].el, rows[i].rect);
      if (info && normalizeZaloTitleKey(info.title) === titleKey) {
        return info.id;
      }
    }
    return '';
  }

  function dispatchZaloWebNotification(title, options) {
    const cleanTitle = title === undefined || title === null ? '' : String(title);
    const opts = options && typeof options === 'object' ? options : {};
    const cleanBody = opts.body === undefined || opts.body === null ? '' : String(opts.body);
    const cleanTag = opts.tag === undefined || opts.tag === null ? '' : String(opts.tag);
    const activeMeta = findActiveZaloThreadMeta();
    const resolvedThreadId = resolveZaloThreadIdFromNotification(cleanTitle, opts);

    sendIpc({
      action: 'notify',
      source: 'web',
      title: cleanTitle,
      body: cleanBody,
      tag: cleanTag || undefined,
      thread_id: resolvedThreadId || undefined,
      active_thread_id: activeMeta.id || undefined,
      active_thread_title: activeMeta.title || undefined,
    });
  }

  function installZaloNotificationShim() {
    class ChatHubNotification {
      static get permission() {
        return 'granted';
      }

      static get maxActions() {
        return 0;
      }

      static requestPermission(callback) {
        if (typeof callback === 'function') {
          try {
            callback('granted');
          } catch {}
        }
        return Promise.resolve('granted');
      }

      constructor(title, options) {
        const opts = options && typeof options === 'object' ? options : {};
        this.title = title === undefined || title === null ? '' : String(title);
        this.body = opts.body === undefined || opts.body === null ? '' : String(opts.body);
        this.tag = opts.tag === undefined || opts.tag === null ? '' : String(opts.tag);
        this.icon = opts.icon === undefined || opts.icon === null ? '' : String(opts.icon);
        this.data = opts.data !== undefined ? opts.data : null;
        this.dir = opts.dir || 'auto';
        this.lang = opts.lang || '';
        this.silent = Boolean(opts.silent);
        this.timestamp = Date.now();
        this.onclick = null;
        this.onshow = null;
        this.onclose = null;
        this.onerror = null;
        this._listeners = new Map();

        dispatchZaloWebNotification(this.title, opts);
      }

      close() {
        if (typeof this.onclose === 'function') {
          try {
            this.onclose(new Event('close'));
          } catch {}
        }
      }

      addEventListener(type, listener) {
        if (typeof type !== 'string' || typeof listener !== 'function') return;
        let set = this._listeners.get(type);
        if (!set) {
          set = new Set();
          this._listeners.set(type, set);
        }
        set.add(listener);
      }

      removeEventListener(type, listener) {
        const set = this._listeners.get(type);
        if (set) set.delete(listener);
      }

      dispatchEvent(event) {
        if (!event || typeof event.type !== 'string') return false;
        const propHandler = this[`on${event.type}`];
        if (typeof propHandler === 'function') {
          try {
            propHandler.call(this, event);
          } catch {}
        }
        const set = this._listeners.get(event.type);
        if (set) {
          for (const fn of Array.from(set)) {
            try {
              fn.call(this, event);
            } catch {}
          }
        }
        return true;
      }
    }

    try {
      Object.defineProperty(window, 'Notification', {
        value: ChatHubNotification,
        configurable: true,
        writable: true,
      });
    } catch {
      try {
        window.Notification = ChatHubNotification;
      } catch {}
    }

    try {
      if (navigator.permissions && typeof navigator.permissions.query === 'function') {
        const origQuery = navigator.permissions.query.bind(navigator.permissions);
        const patchedQuery = function query(descriptor) {
          if (descriptor && descriptor.name === 'notifications') {
            return Promise.resolve({
              name: 'notifications',
              state: 'granted',
              onchange: null,
              addEventListener() {},
              removeEventListener() {},
              dispatchEvent() {
                return false;
              },
            });
          }
          return origQuery(descriptor);
        };
        try {
          Object.defineProperty(navigator.permissions, 'query', {
            value: patchedQuery,
            configurable: true,
            writable: true,
          });
        } catch {
          navigator.permissions.query = patchedQuery;
        }
      }
    } catch {}

    try {
      if (
        typeof ServiceWorkerRegistration === 'function' &&
        ServiceWorkerRegistration.prototype
      ) {
        ServiceWorkerRegistration.prototype.showNotification = function showNotification(
          title,
          options
        ) {
          dispatchZaloWebNotification(title, options);
          return Promise.resolve();
        };
      }
    } catch {}
  }

  installZaloNotificationShim();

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

  let allowSyntheticVisibility = false;
  document.addEventListener(
    'visibilitychange',
    (event) => {
      if (!allowSyntheticVisibility) {
        event.stopImmediatePropagation();
      }
    },
    true
  );

  let isTabActiveInApp = true;
  let unifiedModeActive = false;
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
    if (!isTabActiveInApp && !unifiedModeActive) return false;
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
      body,
      div,
      main,
      nav,
      aside,
      section,
      ul {
        scrollbar-width: none !important;
      }
      html,
      body {
        overflow: hidden !important;
      }
      html.chathub-hide-zalo-rail #main-tab,
      html.chathub-hide-zalo-rail .chathub-zalo-left-rail {
        display: none !important;
        width: 0 !important;
        min-width: 0 !important;
        max-width: 0 !important;
        overflow: hidden !important;
      }
      .chat-item,
      [id^="bb_msg_id_"] {
        contain: style;
      }
    `;
    target.appendChild(style);
  }

  // Hide ONLY Zalo's 64px blue left icon strip (#main-tab) by default and align Zalo's chat
  // list divider to Messenger's live measured split X coordinate so Cmd+1 <-> Cmd+2 has zero jump.
  let targetSidebarX = 373;
  let zaloRailHidden = true;
  let hasSyncedRailAfterListMount = false;
  let cachedZaloRailEl = null;
  let isDispatchingSyntheticResize = false;
  const compensatedOffsets = new Map();

  function isZaloRailEffectivelyHidden() {
    return zaloRailHidden || unifiedModeActive;
  }

  function dispatchSyntheticResize() {
    isDispatchingSyntheticResize = true;
    try {
      window.dispatchEvent(new Event('resize'));
    } catch {}
    isDispatchingSyntheticResize = false;
  }

  function applyRootRailClass() {
    if (!document.documentElement) return;
    document.documentElement.classList.toggle(
      'chathub-hide-zalo-rail',
      isZaloRailEffectivelyHidden()
    );
  }

  function restoreCompensatedOffsets() {
    for (const [el, saved] of compensatedOffsets.entries()) {
      if (!el || !el.style) continue;
      for (const [prop, prev] of saved) {
        if (prev.value) {
          el.style.setProperty(prop, prev.value, prev.priority);
        } else {
          el.style.removeProperty(prop);
        }
      }
    }
    compensatedOffsets.clear();
  }

  function recordAndSetStyle(el, prop, value) {
    if (!el || !el.style) return;
    let saved = compensatedOffsets.get(el);
    if (!saved) {
      saved = [];
      compensatedOffsets.set(el, saved);
    }
    if (!saved.some(([p]) => p === prop)) {
      saved.push([
        prop,
        {
          value: el.style.getPropertyValue(prop),
          priority: el.style.getPropertyPriority(prop),
        },
      ]);
    }
    el.style.setProperty(prop, value, 'important');
  }

  function elementContainsZaloChatList(el) {
    if (!el) return false;
    return Boolean(
      el.querySelector(
        '#contact-search-input, #conversationListId, input[placeholder*="Tìm kiếm" i], input[placeholder*="Search" i]'
      )
    );
  }

  function findZaloLeftRail() {
    if (cachedZaloRailEl && cachedZaloRailEl.isConnected) {
      return cachedZaloRailEl;
    }

    // Primary: Zalo's exact 64px blue icon strip is #main-tab (child inside nav#sidebarNav).
    // NEVER match nav#sidebarNav itself because it also wraps the 344px white chat list.
    const mainTab = document.getElementById('main-tab');
    if (mainTab && !elementContainsZaloChatList(mainTab)) {
      const r = mainTab.getBoundingClientRect();
      if (r.width === 0 || (r.width >= 44 && r.width <= 96)) {
        mainTab.classList.add('chathub-zalo-left-rail');
        cachedZaloRailEl = mainTab;
        return mainTab;
      }
    }

    const tabAnchor = document.querySelector(
      '[data-id="div_Main_TabMsg"], [data-translate-title="STR_TAB_MESSAGE"]'
    );
    if (!tabAnchor) return null;

    const vh = window.innerHeight;
    let cur = tabAnchor.parentElement;
    let best = null;
    let depth = 0;
    while (cur && cur !== document.body && cur !== document.documentElement && depth < 8) {
      if (elementContainsZaloChatList(cur)) {
        break;
      }
      const rect = cur.getBoundingClientRect();
      if (rect.left <= 6 && rect.width >= 44 && rect.width <= 96 && rect.height >= vh - 32) {
        best = cur;
      }
      cur = cur.parentElement;
      depth += 1;
    }

    if (best) {
      best.classList.add('chathub-zalo-left-rail');
      cachedZaloRailEl = best;
    }
    return best;
  }

  function findZaloChatListPane(railEl) {
    const searchInput = document.querySelector(
      '#contact-search-input, input[placeholder*="Tìm kiếm" i], input[placeholder*="Search" i]'
    );
    if (searchInput) {
      let cur = searchInput.parentElement;
      let best = null;
      let depth = 0;
      const vh = window.innerHeight;
      while (cur && cur !== document.body && cur !== document.documentElement && depth < 10) {
        if (railEl && cur.contains(railEl)) break;
        const r = cur.getBoundingClientRect();
        if (r.height >= vh - 40 && r.width >= 200 && r.width <= 560) {
          best = cur;
        }
        cur = cur.parentElement;
        depth += 1;
      }
      if (best) return best;
    }
    if (railEl && railEl.nextElementSibling instanceof Element) {
      const nr = railEl.nextElementSibling.getBoundingClientRect();
      if (nr.height >= window.innerHeight - 40 && nr.width >= 200 && nr.width <= 560) {
        return railEl.nextElementSibling;
      }
    }
    return null;
  }

  function syncZaloLeftRailLayout() {
    applyRootRailClass();
    const railEl = findZaloLeftRail();
    const chatListPane = findZaloChatListPane(railEl);
    if (!railEl || !chatListPane) return false;

    if (!isZaloRailEffectivelyHidden()) {
      restoreCompensatedOffsets();
      dispatchSyntheticResize();
      return true;
    }

    // Safety self-verification: ensure the chat list search box is still visible after hiding the rail.
    const searchBox = document.querySelector(
      '#contact-search-input, input[placeholder*="Tìm kiếm" i], input[placeholder*="Search" i]'
    );
    if (searchBox && searchBox.getBoundingClientRect().width < 50) {
      railEl.classList.remove('chathub-zalo-left-rail');
      cachedZaloRailEl = null;
      if (document.documentElement) {
        document.documentElement.classList.remove('chathub-hide-zalo-rail');
      }
      return false;
    }

    // Align Zalo's left chat list divider to Messenger's exact live split X coordinate.
    if (window.innerWidth >= targetSidebarX + 360) {
      const vh = window.innerHeight;
      const columnChain = [];
      let cur = chatListPane;
      let depth = 0;
      while (cur && cur !== document.body && cur !== document.documentElement && depth < 8) {
        const r = cur.getBoundingClientRect();
        if (r.height >= vh - 40 && r.width >= 200 && r.width <= 560 && r.left <= 96) {
          columnChain.push(cur);
        } else if (columnChain.length > 0 && r.width > 560) {
          break;
        }
        cur = cur.parentElement;
        depth += 1;
      }

      // Check whether the divider line is drawn as a right border on any column node.
      let hasRightBorder = false;
      for (let i = 0; i < columnChain.length; i += 1) {
        const bw = parseFloat(window.getComputedStyle(columnChain[i]).borderRightWidth) || 0;
        if (bw >= 0.5) {
          hasRightBorder = true;
          break;
        }
      }
      const targetW = hasRightBorder ? targetSidebarX + 1 : targetSidebarX;

      if (columnChain.length > 0) {
        const outermost = columnChain[columnChain.length - 1];
        recordAndSetStyle(outermost, 'box-sizing', 'border-box');
        recordAndSetStyle(outermost, 'width', `${targetW}px`);
        recordAndSetStyle(outermost, 'min-width', `${targetW}px`);
        recordAndSetStyle(outermost, 'max-width', `${targetW}px`);
        recordAndSetStyle(outermost, 'flex-basis', `${targetW}px`);
        recordAndSetStyle(outermost, 'flex-grow', '0');
        recordAndSetStyle(outermost, 'flex-shrink', '0');

        for (let i = 0; i < columnChain.length - 1; i += 1) {
          const inner = columnChain[i];
          recordAndSetStyle(inner, 'box-sizing', 'border-box');
          recordAndSetStyle(inner, 'width', '100%');
          recordAndSetStyle(inner, 'min-width', '100%');
          recordAndSetStyle(inner, 'max-width', '100%');
        }
      }
    }

    const paneRect = chatListPane.getBoundingClientRect();
    if (paneRect.left >= 44 && paneRect.left <= 92) {
      let cur = chatListPane;
      let depth = 0;
      const vw = window.innerWidth;
      while (cur && cur !== document.body && cur !== document.documentElement && depth < 6) {
        const cs = window.getComputedStyle(cur);
        const ml = parseFloat(cs.marginLeft) || 0;
        const pl = parseFloat(cs.paddingLeft) || 0;
        const leftPx = parseFloat(cs.left) || 0;
        if (ml >= 44 && ml <= 92) {
          recordAndSetStyle(cur, 'margin-left', '0px');
        }
        if (pl >= 44 && pl <= 92) {
          recordAndSetStyle(cur, 'padding-left', '0px');
        }
        if (
          (cs.position === 'absolute' || cs.position === 'fixed' || cs.position === 'relative') &&
          leftPx >= 44 &&
          leftPx <= 92
        ) {
          recordAndSetStyle(cur, 'left', '0px');
          const r = cur.getBoundingClientRect();
          if (r.width >= vw - 100 && r.width <= vw - 40) {
            recordAndSetStyle(cur, 'width', '100%');
            recordAndSetStyle(cur, 'max-width', '100%');
          }
        }
        if (cs.display === 'grid' && cs.gridTemplateColumns) {
          const cols = cs.gridTemplateColumns.trim().split(/\s+/);
          const firstCol = parseFloat(cols[0]) || 0;
          if (cols.length >= 2 && firstCol >= 44 && firstCol <= 92) {
            recordAndSetStyle(
              cur,
              'grid-template-columns',
              `0px ${cols.slice(1).join(' ')}`
            );
          }
        }
        cur = cur.parentElement;
        depth += 1;
      }
    }

    dispatchSyntheticResize();
    return true;
  }

  let railSyncTimer = null;
  function scheduleZaloRailSync(delayMs, followUpDelays) {
    if (railSyncTimer) {
      clearTimeout(railSyncTimer);
    }
    const remaining = Array.isArray(followUpDelays) ? followUpDelays.slice() : [];
    railSyncTimer = setTimeout(() => {
      railSyncTimer = null;
      const synced = syncZaloLeftRailLayout();
      if (!synced && remaining.length > 0) {
        const nextDelay = remaining.shift();
        scheduleZaloRailSync(nextDelay, remaining);
      }
    }, delayMs);
  }

  window.__chathubSetSidebarWidth = (px) => {
    const n = Math.round(Number(px) || 0);
    if (n < 240 || n > 520) return;
    if (n === targetSidebarX && compensatedOffsets.size > 0) return;
    targetSidebarX = n;
    if (isZaloRailEffectivelyHidden() && !syncZaloLeftRailLayout()) {
      scheduleZaloRailSync(200, [600, 1500]);
    }
  };

  window.__chathubToggleZaloRail = () => {
    if (unifiedModeActive) return true;
    zaloRailHidden = !zaloRailHidden;
    syncZaloLeftRailLayout();
    return zaloRailHidden;
  };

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

  let lastZaloResumeSyncTs = 0;
  let zaloWakeFollowupTimer = null;

  function triggerZaloResumeSync(force) {
    const now = performance.now();
    if (!force && lastZaloResumeSyncTs > 0 && now - lastZaloResumeSyncTs < 1500) {
      return;
    }
    lastZaloResumeSyncTs = now;

    try {
      allowSyntheticVisibility = true;
      document.dispatchEvent(new Event('visibilitychange'));
    } catch {
      // Ignore synthetic dispatch failures in restricted frames.
    } finally {
      allowSyntheticVisibility = false;
    }

    if (navigator.onLine !== false) {
      try {
        window.dispatchEvent(new Event('online'));
      } catch {}
    } else {
      notifyConnectionState();
    }

    tryAutoActivateZalo(true);
    convListUnreadDirty = true;
    syncUnreadCount();
    if (unifiedModeActive) {
      lastUnifiedFingerprint = '';
      zaloScrollResetCount = 0;
      scheduleZaloUnifiedScrape(400, true);
    }
  }

  window.__chathubOnSystemWake = () => {
    triggerZaloResumeSync(true);
    if (zaloWakeFollowupTimer) {
      clearTimeout(zaloWakeFollowupTimer);
    }
    zaloWakeFollowupTimer = setTimeout(() => {
      zaloWakeFollowupTimer = null;
      triggerZaloResumeSync(true);
    }, 2600);
  };

  window.__chathubSetActive = (active) => {
    const wasActive = isTabActiveInApp;
    isTabActiveInApp = Boolean(active);
    if (!isTabActiveInApp && wasActive) {
      captureZaloVisibleMessages(false);
    }
    if (isTabActiveInApp) {
      convListUnreadDirty = true;
      if (isZaloRailEffectivelyHidden() && window.innerWidth >= targetSidebarX + 360) {
        const chatListPane = findZaloChatListPane(cachedZaloRailEl);
        if (
          !chatListPane ||
          Math.abs(Math.round(chatListPane.getBoundingClientRect().right) - targetSidebarX) > 1
        ) {
          if (!syncZaloLeftRailLayout()) {
            scheduleZaloRailSync(120, [400]);
          }
        }
      }
      if (!wasActive) {
        triggerZaloResumeSync(false);
        scheduleZaloArchiveCapture(500);
      }
      setTimeout(() => tryAutoActivateZalo(true), 60);
      setTimeout(() => tryAutoActivateZalo(true), 400);
      setTimeout(() => dismissZaloPcDownloadBanner(false), 120);
    }
  };

  let lastSentUnreadCount = -1;
  let zaloUnreadSyncTimer = null;
  let convListUnreadDirty = true;
  let lastZaloFallbackUnreadScanTs = 0;
  const ZALO_UNREAD_FALLBACK_SAFETY_MS = 18000;

  function parseTitleUnread(title) {
    const m = /^\s*\((\d+)(\+)?\)/.exec(title || '');
    if (!m) return null;
    const n = parseInt(m[1], 10);
    if (!Number.isFinite(n) || n < 0) return null;
    return m[2] && n >= 99 ? 100 : n;
  }

  function isZaloRowMuted(rowEl) {
    return Boolean(
      rowEl &&
        rowEl.querySelector(
          '[class*="mute" i], [class*="bell-off" i], [class*="bell-slash" i], [data-id*="mute" i]'
        )
    );
  }

  function readZaloRowUnreadState(rowEl, rowRect) {
    // Unread detection: STRICTLY check trailing right side of row (>= 65% and >= left+74px)
    // so group member counts on avatars (e.g. 20, 73, 58 at left < 74px) are NEVER misread.
    let unreadCount = 0;
    let unread = false;
    const cls = typeof rowEl.className === 'string' ? rowEl.className : '';
    if (/\bunread\b/i.test(cls)) {
      unread = true;
    }
    const rightThreshold = Math.max(rowRect.left + rowRect.width * 0.65, rowRect.left + 74);
    const explicitBadges = Array.from(
      rowEl.querySelectorAll('.z-noti-badge, [class*="unread"], [class*="badge"]')
    );
    const genericNodes = Array.from(rowEl.querySelectorAll('span, div')).reverse().slice(0, 60);
    const candidates = explicitBadges.concat(genericNodes);
    for (let i = 0; i < candidates.length; i += 1) {
      const b = candidates[i];
      if (b.childElementCount > 0) continue;
      const txt = (b.textContent || '').trim();
      if (!/^([1-9]\d?\+?|99\+|N)$/i.test(txt)) continue;
      const br = b.getBoundingClientRect();
      if (
        br.left < rightThreshold ||
        br.width < 8 ||
        br.width > 40 ||
        br.height < 8 ||
        br.height > 28
      ) {
        continue;
      }
      const isFilledPill = (el) => {
        if (!el) return false;
        const bg = window.getComputedStyle(el).backgroundColor || '';
        return Boolean(bg && bg !== 'rgba(0, 0, 0, 0)' && bg !== 'transparent');
      };
      const parentPill =
        b.parentElement &&
        b.parentElement !== rowEl &&
        b.parentElement.getBoundingClientRect().width <= 44 &&
        b.parentElement.getBoundingClientRect().height <= 30 &&
        isFilledPill(b.parentElement);
      if (isFilledPill(b) || parentPill) {
        unread = true;
        if (/^99\+$/i.test(txt)) {
          unreadCount = 100;
        } else {
          const parsed = parseInt(txt, 10);
          if (Number.isFinite(parsed) && parsed > 0) {
            unreadCount = parsed;
          }
        }
        break;
      }
    }

    // Fallback for groups/threads rendering only a small solid circular unread dot (no number/N).
    if (!unread) {
      for (let i = 0; i < candidates.length; i += 1) {
        const dot = candidates[i];
        if (!dot || dot.childElementCount > 0) continue;
        if ((dot.textContent || '').trim() !== '') continue;
        const ow = dot.offsetWidth;
        const oh = dot.offsetHeight;
        if (ow < 6 || ow > 14 || oh < 6 || oh > 14 || Math.abs(ow - oh) > 2) continue;
        const dr = dot.getBoundingClientRect();
        if (
          dr.left < rightThreshold ||
          dr.width < 6 ||
          dr.width > 14 ||
          dr.height < 6 ||
          dr.height > 14
        ) {
          continue;
        }
        const dcs = window.getComputedStyle(dot);
        if (dcs.backgroundImage && dcs.backgroundImage !== 'none') continue;
        const rawBr = (dcs.borderTopLeftRadius || dcs.borderRadius || '').trim();
        const brPx = rawBr.endsWith('%')
          ? (parseFloat(rawBr) / 100) * dr.width
          : parseFloat(rawBr) || 0;
        if (brPx < dr.width / 2 - 1) continue;
        const m = /^rgba?\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)(?:\s*,\s*([0-9.]+))?\s*\)$/i.exec(
          dcs.backgroundColor || ''
        );
        if (!m) continue;
        const r = Number(m[1]);
        const g = Number(m[2]);
        const b = Number(m[3]);
        const a = m[4] === undefined ? 1 : Number(m[4]);
        if (a < 0.75) continue;
        const isNearWhite = r >= 235 && g >= 235 && b >= 235;
        const isGreenOnlineDot = g >= 150 && g > r + 30 && g > b + 30;
        if (!isNearWhite && !isGreenOnlineDot) {
          unread = true;
          break;
        }
      }
    }

    return {
      unread,
      unreadCount: unreadCount || (unread ? 1 : 0),
    };
  }

  function readZaloUnreadCount() {
    // 1. Zalo Web puts exact Zalo-only unread counts in document.title when > 0, e.g. "(3) Zalo".
    const fromTitle = parseTitleUnread(document.title);
    if (fromTitle !== null && fromTitle > 0) {
      return fromTitle;
    }

    // 2. Primary Messages tab numeric badge in Zalo Web left nav if present.
    const selectors = [
      '[data-id="div_Main_TabMsg"] .z-noti-badge',
      '[data-id="div_Main_TabMsg"] [class*="badge"]',
      '[data-translate-title="STR_TAB_MESSAGE"] [class*="badge"]',
    ];
    for (const sel of selectors) {
      const el = document.querySelector(sel);
      if (!el) continue;
      const txt = (el.textContent || '').trim();
      const m = /^(\d{1,3})(\+)?$/.exec(txt);
      if (m) {
        const n = parseInt(m[1], 10);
        if (Number.isFinite(n) && n > 0) {
          return m[2] && n >= 99 ? 100 : n;
        }
      }
    }

    // 3. Fallback: scan #conversationListId rows (skip promo & muted, preserve last count while searching).
    // Skip redundant 40-row scans on 6s/10s idle ticks when convListObserver saw zero DOM changes.
    const nowTs = performance.now();
    if (
      observedConvListEl &&
      observedConvListEl.isConnected &&
      !convListUnreadDirty &&
      lastSentUnreadCount >= 0 &&
      nowTs - lastZaloFallbackUnreadScanTs < ZALO_UNREAD_FALLBACK_SAFETY_MS
    ) {
      return lastSentUnreadCount;
    }

    const searchInput = document.getElementById('contact-search-input');
    if (searchInput instanceof HTMLInputElement && searchInput.value.trim() !== '') {
      return null;
    }
    if (lastSentUnreadCount >= 0 && inspectZaloSidebarFilterState().isFiltered) {
      return null;
    }
    if (isStepScrollingZalo) {
      return null;
    }
    if (isZaloAuthScreen()) {
      convListUnreadDirty = false;
      lastZaloFallbackUnreadScanTs = nowTs;
      return 0;
    }
    const root = document.getElementById('conversationListId') || findZaloConversationListRoot();
    if (!root) {
      return lastSentUnreadCount >= 0 ? null : 0;
    }

    convListUnreadDirty = false;
    lastZaloFallbackUnreadScanTs = nowTs;

    const rows = collectZaloConversationRows(root);
    let total = 0;
    const limit = Math.min(rows.length, 40);
    for (let i = 0; i < limit; i += 1) {
      const rowEl = rows[i].el;
      const fullText = (rowEl.textContent || '').trim();
      if (!fullText || ZALO_PROMO_RE.test(fullText)) continue;
      if (isZaloRowMuted(rowEl)) continue;
      const state = readZaloRowUnreadState(rowEl, rows[i].rect);
      if (state.unread) {
        total += state.unreadCount;
      }
    }
    return total;
  }

  function scheduleZaloUnreadSync(delayMs) {
    if (zaloUnreadSyncTimer) return;
    zaloUnreadSyncTimer = setTimeout(() => {
      zaloUnreadSyncTimer = null;
      syncUnreadCount();
    }, typeof delayMs === 'number' ? delayMs : 250);
  }

  function syncUnreadCount() {
    ensureZaloConvListObserver();
    if (!hasSyncedRailAfterListMount && document.getElementById('conversationListId')) {
      hasSyncedRailAfterListMount = true;
      if (isZaloRailEffectivelyHidden()) {
        scheduleZaloRailSync(80, [400]);
      }
    }
    if (isTabActiveInApp) {
      dismissZaloPcDownloadBanner(false);
    }
    const prevCount = lastSentUnreadCount;
    const count = readZaloUnreadCount();
    if (count === null || count === prevCount) return;
    lastSentUnreadCount = count;
    sendIpc({ action: 'unread_count', count });
    if (prevCount >= 0 && count > prevCount) {
      scheduleZaloDomNotifyCheck(400);
    }
  }

  function notifyConnectionState() {
    sendIpc({ action: 'connection_state', online: navigator.onLine !== false });
  }

  // Auto-dismiss Zalo Web's "Sử dụng Zalo PC ... Tải ngay" top nag banner so
  // the workspace feels native and reclaims vertical height cleanly via Zalo's own close handler.
  const ZALO_PC_NAG_HINT_RE = /tải\s*ngay|download|lưu\s*trữ|dữ\s*liệu\s*trò\s*chuyện/i;
  let lastNagDismissCheckTs = 0;

  function matchesZaloPcNagBanner(el, vw) {
    if (!(el instanceof Element) || !el.isConnected) return false;
    const rect = el.getBoundingClientRect();
    if (
      rect.top < -4 ||
      rect.top > 48 ||
      rect.height < 24 ||
      rect.height > 84 ||
      rect.width < Math.min(340, vw * 0.42)
    ) {
      return false;
    }
    const txt = (el.textContent || '').trim();
    if (!txt || txt.length > 320) return false;
    return /zalo\s*pc/i.test(txt) && ZALO_PC_NAG_HINT_RE.test(txt);
  }

  function findZaloPcNagBanner() {
    if (!document.body) return null;
    const vw = window.innerWidth;
    if (vw < 320) return null;

    // Pass 1 (O(1), <0.05ms): hit-test top strip across full window & right chat pane.
    const probePoints = [
      [Math.round(vw * 0.5), 18],
      [Math.round(vw * 0.68), 18],
      [Math.round(vw * 0.5), 34],
      [Math.round(vw * 0.68), 34],
    ];
    for (let i = 0; i < probePoints.length; i += 1) {
      const [px, py] = probePoints[i];
      if (px <= 0 || px >= vw) continue;
      const hit = document.elementFromPoint(px, py);
      if (!(hit instanceof Element)) continue;
      let cur = hit;
      let best = null;
      let depth = 0;
      while (cur && cur !== document.body && cur !== document.documentElement && depth < 12) {
        if (matchesZaloPcNagBanner(cur, vw)) {
          best = cur;
        }
        cur = cur.parentElement;
        depth += 1;
      }
      if (best) return best;
    }

    // Pass 2: targeted selector fallback (never scans thousands of unrelated sidebar divs).
    const candidates = document.querySelectorAll(
      '[class*="banner" i], [class*="notice" i], [class*="download" i], [class*="zpc" i], [class*="tip" i], [data-id*="Banner" i], [data-id*="Download" i]'
    );
    const limit = Math.min(candidates.length, 80);
    for (let i = 0; i < limit; i += 1) {
      if (matchesZaloPcNagBanner(candidates[i], vw)) {
        return candidates[i];
      }
    }
    return null;
  }

  function dismissZaloPcDownloadBanner(force) {
    if (!document.body) return false;
    const now = performance.now();
    if (!force && now - lastNagDismissCheckTs < 1500) return false;
    lastNagDismissCheckTs = now;

    const banner = findZaloPcNagBanner();
    if (!banner) return false;

    const rect = banner.getBoundingClientRect();
    const closeTargets = Array.from(
      banner.querySelectorAll(
        '[class*="close" i], [data-id*="close" i], button, [role="button"], i, svg, span, div'
      )
    );
    let closeBtn = null;
    for (let i = closeTargets.length - 1; i >= 0; i -= 1) {
      const c = closeTargets[i];
      const cr = c.getBoundingClientRect();
      if (
        cr.width >= 8 &&
        cr.width <= 48 &&
        cr.height >= 8 &&
        cr.height <= 48 &&
        cr.right >= rect.right - 64
      ) {
        closeBtn = c;
        break;
      }
    }

    if (closeBtn) {
      try {
        const cr = closeBtn.getBoundingClientRect();
        const opts = {
          bubbles: true,
          cancelable: true,
          composed: true,
          view: window,
          button: 0,
          which: 1,
          clientX: Math.round(cr.left + cr.width * 0.5),
          clientY: Math.round(cr.top + cr.height * 0.5),
        };
        closeBtn.dispatchEvent(new MouseEvent('mousedown', { ...opts, buttons: 1 }));
        closeBtn.dispatchEvent(new MouseEvent('mouseup', { ...opts, buttons: 0 }));
        closeBtn.dispatchEvent(new MouseEvent('click', { ...opts, buttons: 0 }));
      } catch {}
    }

    // Fallback: if Zalo did not unmount the banner via its close handler, collapse it cleanly
    // and trigger a synthetic resize so chat height expands to fill the reclaimed strip.
    setTimeout(() => {
      if (banner.isConnected && banner.getBoundingClientRect().height > 0) {
        banner.style.setProperty('display', 'none', 'important');
        dispatchSyntheticResize();
      }
    }, 140);
    return true;
  }

  // ---------------------------------------------------------------------------
  // Detached Image Viewer (PA 3+): 7-Gate Click Hook + Native Lightbox Detach
  // ---------------------------------------------------------------------------
  const MAX_ZALO_PREVIEW_BLOB_BYTES = 20 * 1024 * 1024;
  const ZALO_DETACH_BTN_ID = 'chathub-detach-lightbox-btn';
  const ZALO_ARCHIVE_HINT_PILL_ID = 'chathub-zalo-archive-hint-pill';
  const ZALO_BACKFILL_PILL_ID = 'chathub-zalo-backfill-pill';
  const ZALO_DURATION_TEXT_RE = /^\d{1,2}:\d{2}(?::\d{2})?$/;
  const ZALO_TIMESTAMP_HINT_RE =
    /(?:sendtime|send-time|card-send-time|message-time|timestamp|time-stamp|msg-time|photo-time|card-time|img-time|send-status|\btime\b)/i;
  const ZALO_NON_PHOTO_CONTAINER_SELECTOR =
    '#conversationListId, #main-tab, #header, .header, [class*="chat-header" i], #chatInput, .chat-input, [class*="chat-input" i], [class*="preview-img-input" i], #richInput, .composer, [contenteditable="true"], [role="textbox"], .zl-modal, .z-modal, #image-show__thumb, .image-show, [class*="image-show" i], [class*="media-viewer" i], [role="dialog"], [role="menu"], [role="listbox"], .zl-popover, [class*="popover" i], [class*="context-menu" i], #chatInfo, .chat-info, [class*="chat-info" i], [id*="chatInfo" i]';
  const ZALO_VIDEO_PLAY_LABEL_RE =
    /\b(?:play(?:\s+video)?|watch\s+video|video\s+player|reel)\b|phát\s*(?:video|lại)|xem\s+video/i;
  const ZALO_OVERLAY_CTRL_LABEL_RE =
    /(?:\b(?:play|forward|share|react|reply|download|delete|close|more|menu|pin|save)\b|phát\s*(?:video|lại)|chuyển\s*tiếp|chia\s*sẻ|bày\s*tỏ|trả\s*lời|tải\s*xuống|xóa|đóng|tùy\s*chọn|ghim|thu\s*hồi|lưu)/i;
  const ZALO_STICKER_SRC_RE = /(?:\/stickers?\/|sticker|emoji|giphy\.com|tenor\.com|\.gif(?:\?|$))/i;
  const ZALO_AVATAR_SRC_RE = /(?:-ava-talk|\/avatar\/|avatar_)/i;

  function isZaloEditableTarget(el) {
    if (!(el instanceof Element)) return false;
    return Boolean(
      el.closest('input, textarea, select, [contenteditable="true"], [contenteditable=""], [role="textbox"]')
    );
  }

  function isAllowedZaloPreviewUrl(rawUrl) {
    let parsed;
    try {
      parsed = new URL(rawUrl, window.location.href);
    } catch {
      return false;
    }
    if (parsed.protocol !== 'https:') return false;
    const host = (parsed.hostname || '').toLowerCase();
    return Boolean(host) && (isTrustedZaloHost(host) || isZaloInfraHost(host));
  }

  function pickBestZaloImageSrc(img) {
    if (!(img instanceof HTMLImageElement)) return '';
    let bestUrl = '';
    let bestScore = -1;
    const srcset = (img.getAttribute('srcset') || '').trim();
    if (srcset) {
      const candidates = srcset.split(/,\s+(?=(?:https?:|blob:|data:|\/))/i);
      for (let i = 0; i < candidates.length; i += 1) {
        const parts = candidates[i].trim().split(/\s+/);
        const rawCandidate = parts[0] || '';
        if (!rawCandidate) continue;
        const descriptor = parts[1] || '';
        let score = 0;
        if (descriptor.endsWith('w')) {
          score = parseFloat(descriptor) || 0;
        } else if (descriptor.endsWith('x')) {
          score = (parseFloat(descriptor) || 1) * 1000;
        }
        if (score >= bestScore) {
          bestScore = score;
          bestUrl = rawCandidate;
        }
      }
    }
    const chosen = bestUrl || img.currentSrc || img.getAttribute('src') || '';
    if (!chosen) return '';
    if (chosen.startsWith('blob:') || chosen.startsWith('data:')) {
      return chosen;
    }
    try {
      return new URL(chosen, window.location.href).toString();
    } catch {
      return '';
    }
  }

  function extractZaloImageTitleHint(img) {
    const rawAlt = (img.getAttribute('alt') || '').replace(/\s+/g, ' ').trim();
    if (rawAlt && rawAlt.length <= 64 && !/^(?:ảnh|image|photo|picture|img)$/i.test(rawAlt)) {
      return rawAlt;
    }
    return undefined;
  }

  function dispatchZaloImagePreview(img) {
    const src = pickBestZaloImageSrc(img);
    if (!src) return false;
    const title = extractZaloImageTitleHint(img);

    if (src.startsWith('data:image/')) {
      if (/^data:image\/svg/i.test(src)) return false;
      const idx = src.indexOf(';base64,');
      if (idx < 0) return false;
      const b64 = src.slice(idx + 8);
      if (!b64 || b64.length * 0.75 > MAX_ZALO_PREVIEW_BLOB_BYTES) return false;
      sendIpc({ action: 'open_image_preview', data_base64: b64, title });
      return true;
    }

    if (src.startsWith('blob:')) {
      fetch(src)
        .then((res) => res.blob())
        .then((blob) => {
          if (!blob || blob.size <= 0 || blob.size > MAX_ZALO_PREVIEW_BLOB_BYTES) return;
          if (blob.type && /svg/i.test(blob.type)) return;
          const reader = new FileReader();
          reader.onload = () => {
            const result = typeof reader.result === 'string' ? reader.result : '';
            const idx = result.indexOf(';base64,');
            if (idx < 0) return;
            const b64 = result.slice(idx + 8);
            if (b64) {
              sendIpc({ action: 'open_image_preview', data_base64: b64, title });
            }
          };
          reader.readAsDataURL(blob);
        })
        .catch(() => {});
      return true;
    }

    if (src.startsWith('https://') && isAllowedZaloPreviewUrl(src)) {
      sendIpc({ action: 'open_image_preview', url: src, title });
      return true;
    }
    return false;
  }

  function isSmallZaloOverlayControl(el) {
    if (!(el instanceof Element)) return false;
    const ctrl = el.closest(
      'button, [role="button"], [role="menuitem"], .msg-action, [class*="reaction" i], [class*="action-btn" i], [class*="forward" i], [class*="share-btn" i]'
    );
    if (!ctrl) return false;
    const r = ctrl.getBoundingClientRect();
    if (r.width > 0 && r.height > 0 && r.width <= 76 && r.height <= 76) {
      return true;
    }
    if (r.width > 0 && r.height > 0 && r.width <= 120 && r.height <= 120) {
      const label = `${ctrl.getAttribute('aria-label') || ''} ${ctrl.getAttribute('title') || ''} ${ctrl.getAttribute('data-translate-title') || ''}`;
      if (ZALO_OVERLAY_CTRL_LABEL_RE.test(label)) {
        return true;
      }
    }
    return false;
  }

  function findClickedZaloChatImage(event) {
    if (typeof document.elementsFromPoint === 'function') {
      const stack = document.elementsFromPoint(event.clientX, event.clientY);
      for (let i = 0; i < stack.length && i < 16; i += 1) {
        const el = stack[i];
        if (
          el instanceof Element &&
          el.closest(`#${ZALO_ARCHIVE_HINT_PILL_ID}, #${ZALO_BACKFILL_PILL_ID}`)
        ) {
          return null;
        }
        if (el instanceof HTMLImageElement) {
          return el;
        }
        if (isSmallZaloOverlayControl(el)) {
          return null;
        }
      }
    }

    if (!(event.target instanceof Element)) return null;
    if (event.target.closest(`#${ZALO_ARCHIVE_HINT_PILL_ID}, #${ZALO_BACKFILL_PILL_ID}`)) {
      return null;
    }
    if (event.target instanceof HTMLImageElement) return event.target;
    if (isSmallZaloOverlayControl(event.target)) return null;

    let cur = event.target;
    for (let depth = 0; cur && depth < 4; depth += 1) {
      const r = cur.getBoundingClientRect();
      if (r.width > 960 || r.height > 960) break;
      const imgs = cur.querySelectorAll('img');
      if (imgs.length === 1) {
        const candidate = imgs[0];
        const ir = candidate.getBoundingClientRect();
        if (
          event.clientX >= ir.left &&
          event.clientX <= ir.right &&
          event.clientY >= ir.top &&
          event.clientY <= ir.bottom
        ) {
          return candidate;
        }
      }
      cur = cur.parentElement;
    }
    return null;
  }

  function hasZaloCircularRadius(el, rect) {
    if (Math.abs(rect.width - rect.height) <= 14 && rect.width <= 160) {
      const cs = window.getComputedStyle(el);
      const radius = (cs.borderTopLeftRadius || '').trim();
      if (radius.endsWith('%')) {
        if (parseFloat(radius) >= 45) return true;
      } else {
        const px = parseFloat(radius) || 0;
        if (px >= Math.min(rect.width, rect.height) * 0.45) return true;
      }
    }
    return false;
  }

  function isZaloAvatarImage(img, rect) {
    if (img.closest('.zavatar, [class*="avatar" i]')) return true;
    const src = img.currentSrc || img.getAttribute('src') || '';
    if (ZALO_AVATAR_SRC_RE.test(src)) return true;
    return hasZaloCircularRadius(img, rect);
  }

  function isZaloTimestampNode(el, stopAt) {
    let cur = el;
    while (cur && cur !== stopAt && cur !== document.body) {
      if (cur.tagName === 'TIME') return true;
      const cls = typeof cur.className === 'string' ? cur.className : '';
      const meta = `${cur.id || ''} ${cls} ${cur.getAttribute('data-id') || ''} ${cur.getAttribute('data-testid') || ''}`;
      if (ZALO_TIMESTAMP_HINT_RE.test(meta)) return true;
      cur = cur.parentElement;
    }
    return false;
  }

  function hasCenteredZaloPlayOverlay(container, rect) {
    const nodes = container.querySelectorAll('svg, i, button, [role="button"], [class*="play" i]');
    const limit = Math.min(nodes.length, 24);
    const centerX = rect.left + rect.width * 0.5;
    const centerY = rect.top + rect.height * 0.5;
    const tolX = Math.max(26, rect.width * 0.24);
    const tolY = Math.max(26, rect.height * 0.24);
    for (let i = 0; i < limit; i += 1) {
      const nr = nodes[i].getBoundingClientRect();
      if (nr.width < 18 || nr.width > 92 || nr.height < 18 || nr.height > 92) continue;
      const nx = nr.left + nr.width * 0.5;
      const ny = nr.top + nr.height * 0.5;
      if (Math.abs(nx - centerX) <= tolX && Math.abs(ny - centerY) <= tolY) {
        return true;
      }
    }
    return false;
  }

  function hasZaloDurationHint(el, stopAt) {
    let cur = el;
    while (cur && cur !== stopAt && cur !== document.body) {
      const cls = typeof cur.className === 'string' ? cur.className : cur.getAttribute('class') || '';
      const meta = `${cur.id || ''} ${cls} ${cur.getAttribute('data-id') || ''}`;
      if (/(?:duration|video|length|media-time)/i.test(meta)) return true;
      cur = cur.parentElement;
    }
    return false;
  }

  function hasZaloVideoThumbnailCues(img, rect) {
    if (img.closest('[class*="video" i], [data-id*="Video" i]')) return true;
    let cur = img.parentElement;
    for (let depth = 0; cur && depth < 4; depth += 1) {
      const cr = cur.getBoundingClientRect();
      if (cr.width > rect.width + 100 || cr.height > rect.height + 100) break;
      if (cur.querySelector('video')) return true;
      if (
        cur.querySelector(
          '.fa-play, [class*="play-icon" i], [class*="icon-play" i], [class*="btn-play" i], [class*="video-play" i], [data-id*="Play" i]'
        )
      ) {
        return true;
      }
      const labeled = cur.querySelectorAll('[aria-label], [title], [data-translate-title]');
      const labeledLimit = Math.min(labeled.length, 24);
      for (let i = 0; i < labeledLimit; i += 1) {
        const node = labeled[i];
        const lbl = `${node.getAttribute('aria-label') || ''} ${node.getAttribute('title') || ''} ${node.getAttribute('data-translate-title') || ''}`;
        if (ZALO_VIDEO_PLAY_LABEL_RE.test(lbl)) {
          return true;
        }
      }
      const spans = cur.querySelectorAll('span, div');
      const limit = Math.min(spans.length, 24);
      let centeredPlayChecked = false;
      let centeredPlayFound = false;
      for (let i = 0; i < limit; i += 1) {
        const el = spans[i];
        if (el.children.length > 0) continue;
        const txt = (el.textContent || '').trim();
        if (!txt || !ZALO_DURATION_TEXT_RE.test(txt)) continue;
        if (isZaloTimestampNode(el, cur)) continue;
        const er = el.getBoundingClientRect();
        if (
          er.width > 0 &&
          er.height > 0 &&
          er.left >= rect.left - 4 &&
          er.right <= rect.right + 4 &&
          er.top >= rect.top - 4 &&
          er.bottom <= rect.bottom + 4
        ) {
          if (hasZaloDurationHint(el, cur)) {
            return true;
          }
          if (!centeredPlayChecked) {
            centeredPlayChecked = true;
            centeredPlayFound = hasCenteredZaloPlayOverlay(cur, rect);
          }
          if (centeredPlayFound) {
            return true;
          }
        }
      }
      cur = cur.parentElement;
    }
    return false;
  }

  function extractZaloBgImageUrl(el) {
    if (!(el instanceof Element)) return '';
    const bg = window.getComputedStyle(el).backgroundImage || '';
    if (!bg || bg === 'none') return '';
    const m = /url\(\s*["']?(https:\/\/[^"')\s]+)["']?\s*\)/i.exec(bg);
    if (!m) return '';
    const url = m[1];
    if (!isAllowedZaloPreviewUrl(url)) return '';
    if (ZALO_STICKER_SRC_RE.test(url) || ZALO_AVATAR_SRC_RE.test(url)) return '';
    return url;
  }

  function findClickedZaloBgPhoto(event) {
    if (hasZaloFullscreenOverlay()) return null;
    if (event.clientY < 64) return null;
    const msgContainer =
      document.getElementById('messageViewContainer') ||
      document.getElementById('messageView');
    if (!msgContainer) return null;
    if (typeof document.elementsFromPoint !== 'function') return null;

    const stack = document.elementsFromPoint(event.clientX, event.clientY);
    for (let i = 0; i < stack.length && i < 12; i += 1) {
      const el = stack[i];
      if (
        el instanceof Element &&
        el.closest(`#${ZALO_ARCHIVE_HINT_PILL_ID}, #${ZALO_BACKFILL_PILL_ID}`)
      ) {
        return null;
      }
      if (isSmallZaloOverlayControl(el)) return null;
      if (!(el instanceof Element) || !msgContainer.contains(el)) continue;
      if (el.closest(ZALO_NON_PHOTO_CONTAINER_SELECTOR)) continue;
      const url = extractZaloBgImageUrl(el);
      if (!url) continue;
      const rect = el.getBoundingClientRect();
      if (rect.width < 64 || rect.height < 64) continue;
      if (rect.top < 64 && rect.height < 110) continue;
      if (
        el.closest(
          '.zavatar, [class*="avatar" i], [class*="sticker" i], [class*="emoji" i], [class*="gif" i], [data-id*="Sticker" i], [class*="link-preview" i], [class*="card-link" i], [class*="url-preview" i], .card--link'
        )
      ) {
        continue;
      }
      if (hasZaloCircularRadius(el, rect)) continue;
      if (hasZaloVideoThumbnailCues(el, rect)) continue;
      return { el, url };
    }
    return null;
  }

  function isDetachableZaloChatImage(img, event) {
    if (!(img instanceof HTMLImageElement)) return false;

    // Gate 7: Never intercept inside Zalo's native lightbox (Option+Click)
    if (hasZaloFullscreenOverlay()) return false;

    // Gate 1: Strictly inside Zalo message viewport; exclude lists, rail, header, composer, info panel, modals
    const msgContainer =
      document.getElementById('messageViewContainer') ||
      document.getElementById('messageView');
    if (!msgContainer || !msgContainer.contains(img)) return false;
    if (img.closest(ZALO_NON_PHOTO_CONTAINER_SELECTOR)) {
      return false;
    }
    if (event.clientY < 64) return false;
    const rect = img.getBoundingClientRect();
    if (rect.top < 64 && rect.height < 110) return false;

    // Gate 2: Minimum size gate (supports 64px+ multi-photo album tiles)
    if (rect.width < 64 || rect.height < 64) return false;
    if (img.complete && (img.naturalWidth < 60 || img.naturalHeight < 60)) return false;

    // Gate 3: Exclude avatars
    if (isZaloAvatarImage(img, rect)) return false;

    // Gate 4: Exclude stickers, emoji, animated GIFs
    const src = img.currentSrc || img.getAttribute('src') || '';
    if (!src || ZALO_STICKER_SRC_RE.test(src)) return false;
    if (
      img.closest(
        '[class*="sticker" i], [class*="emoji" i], [class*="gif" i], [data-id*="Sticker" i]'
      )
    ) {
      return false;
    }

    // Gate 5: Exclude video thumbnails
    if (hasZaloVideoThumbnailCues(img, rect)) return false;

    // Gate 6: Exclude link preview cards (explicit classes or external <a href>)
    if (
      img.closest(
        '[class*="link-preview" i], [class*="card-link" i], [class*="url-preview" i], .card--link'
      )
    ) {
      return false;
    }
    const anchor = img.closest('a[href]');
    if (anchor) {
      const href = anchor.getAttribute('href') || '';
      if (href && !href.startsWith('#')) {
        try {
          const parsed = new URL(href, window.location.href);
          if (!isTrustedZaloHost(parsed.hostname) && !isZaloInfraHost(parsed.hostname)) {
            return false;
          }
        } catch {
          return false;
        }
      }
    } else {
      let cardEl = img.parentElement;
      for (let depth = 0; cardEl && depth < 3 && cardEl !== msgContainer; depth += 1) {
        const cr = cardEl.getBoundingClientRect();
        if (cr.width > rect.width + 80 || cr.height > rect.height + 140) break;
        const cardLink = cardEl.querySelector('a[href]');
        if (cardLink) {
          try {
            const parsed = new URL(cardLink.getAttribute('href') || '', window.location.href);
            if (!isTrustedZaloHost(parsed.hostname) && !isZaloInfraHost(parsed.hostname)) {
              return false;
            }
          } catch {}
        }
        cardEl = cardEl.parentElement;
      }
    }

    return true;
  }

  function findZaloLightboxImage() {
    if (!hasZaloFullscreenOverlay()) return null;
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    if (vw < 360 || vh < 260) return null;

    const videos = document.querySelectorAll('video');
    for (let i = 0; i < videos.length; i += 1) {
      const vr = videos[i].getBoundingClientRect();
      if (vr.width >= vw * 0.32 && vr.height >= vh * 0.32) {
        return null;
      }
    }

    const msgContainer = document.getElementById('messageViewContainer');
    const convList = document.getElementById('conversationListId');
    const pickLargestFrom = (nodes, allowShifted) => {
      let bestImg = null;
      let bestArea = 0;
      const minDim = allowShifted ? 120 : 140;
      for (let i = 0; i < nodes.length; i += 1) {
        const img = nodes[i];
        if (convList && convList.contains(img)) continue;
        if (img.closest('.zavatar, [class*="avatar" i]')) continue;
        const r = img.getBoundingClientRect();
        if (r.width < minDim || r.height < minDim) continue;
        if (r.height <= 96 && r.top >= vh - 150) continue;
        if (allowShifted) {
          if (r.right < vw * 0.1 || r.left > vw * 0.9 || r.bottom < vh * 0.08 || r.top > vh * 0.95) {
            continue;
          }
        } else if (
          r.right < vw * 0.18 ||
          r.left > vw * 0.82 ||
          r.bottom < vh * 0.14 ||
          r.top > vh * 0.86
        ) {
          continue;
        }
        if (img.complete && img.naturalWidth === 0) continue;
        const cs = window.getComputedStyle(img);
        if (cs.visibility === 'hidden' || cs.display === 'none' || parseFloat(cs.opacity) < 0.1) {
          continue;
        }
        const area = r.width * r.height;
        if (area > bestArea) {
          bestArea = area;
          bestImg = img;
        }
      }
      return bestImg;
    };

    const modalImgs = document.querySelectorAll(
      '#image-show__thumb img, .image-show img, [class*="image-show" i] img, [class*="media-viewer" i] img, .zl-modal img, .z-modal img, [role="dialog"] img'
    );
    const inModal = pickLargestFrom(modalImgs, true);
    if (inModal) return inModal;

    const allImgs = Array.from(document.querySelectorAll('img')).filter(
      (img) => (!msgContainer || !msgContainer.contains(img)) && (!convList || !convList.contains(img))
    );
    return pickLargestFrom(allImgs, false);
  }

  const ZALO_LB_REPAIR_PROPS = [
    'position',
    'top',
    'left',
    'right',
    'bottom',
    'transform',
    'margin',
    'max-width',
    'max-height',
    'width',
    'height',
    'object-fit',
    'z-index',
  ];
  let repairedZaloLbImg = null;
  let repairedZaloLbSavedStyle = null;
  let zaloLbResizeTriedSrc = '';
  let zaloLbUserInteractedSrc = '';
  let zaloLbRepairRecheckTimer = null;

  function restoreZaloLightboxImageStyle() {
    if (repairedZaloLbImg && repairedZaloLbImg.style && repairedZaloLbSavedStyle) {
      for (let i = 0; i < ZALO_LB_REPAIR_PROPS.length; i += 1) {
        const prop = ZALO_LB_REPAIR_PROPS[i];
        const prev = repairedZaloLbSavedStyle[prop];
        if (prev && prev.value) {
          repairedZaloLbImg.style.setProperty(prop, prev.value, prev.priority);
        } else {
          repairedZaloLbImg.style.removeProperty(prop);
        }
      }
      delete repairedZaloLbImg.dataset.chathubLbRepaired;
    }
    repairedZaloLbImg = null;
    repairedZaloLbSavedStyle = null;
  }

  function isZaloLightboxImageMispositioned(lbImg) {
    if (!lbImg || !lbImg.isConnected) return false;
    if (!lbImg.complete || lbImg.naturalWidth <= 0 || lbImg.naturalHeight <= 0) return false;
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    if (vw < 360 || vh < 260) return false;
    const r = lbImg.getBoundingClientRect();
    const canvasTop = 44;
    const canvasBottom = Math.max(canvasTop + 120, vh - 56);
    const canvasH = canvasBottom - canvasTop;
    const visH = Math.max(0, Math.min(r.bottom, canvasBottom) - Math.max(r.top, canvasTop));
    const isZoomedLarge = r.width >= vw * 0.75 || r.height >= canvasH * 0.85;
    const pushedDown = r.top > canvasTop + canvasH * 0.5 && r.bottom > canvasBottom - 24;
    const pushedUp = r.bottom < canvasTop + canvasH * 0.35;
    const heavilyClipped = r.height >= 120 && visH < r.height * 0.55;
    return !isZoomedLarge && (pushedDown || pushedUp || heavilyClipped);
  }

  function repairZaloLightboxLayout(lbImg) {
    if (!lbImg) {
      restoreZaloLightboxImageStyle();
      zaloLbResizeTriedSrc = '';
      zaloLbUserInteractedSrc = '';
      if (zaloLbRepairRecheckTimer) {
        clearTimeout(zaloLbRepairRecheckTimer);
        zaloLbRepairRecheckTimer = null;
      }
      return;
    }
    const srcKey = lbImg.currentSrc || lbImg.getAttribute('src') || '';
    if (repairedZaloLbImg && repairedZaloLbImg !== lbImg) {
      restoreZaloLightboxImageStyle();
    }
    if (srcKey && zaloLbUserInteractedSrc === srcKey) {
      return;
    }
    if (lbImg.dataset.chathubLbRepaired === '1') {
      return;
    }
    if (!isZaloLightboxImageMispositioned(lbImg)) {
      return;
    }
    if (zaloLbResizeTriedSrc !== srcKey) {
      zaloLbResizeTriedSrc = srcKey;
      dispatchSyntheticResize();
      if (zaloLbRepairRecheckTimer) {
        clearTimeout(zaloLbRepairRecheckTimer);
      }
      zaloLbRepairRecheckTimer = setTimeout(() => {
        zaloLbRepairRecheckTimer = null;
        syncZaloLightboxDetachBtn();
      }, 140);
      return;
    }

    const saved = {};
    for (let i = 0; i < ZALO_LB_REPAIR_PROPS.length; i += 1) {
      const prop = ZALO_LB_REPAIR_PROPS[i];
      saved[prop] = {
        value: lbImg.style.getPropertyValue(prop),
        priority: lbImg.style.getPropertyPriority(prop),
      };
    }
    repairedZaloLbImg = lbImg;
    repairedZaloLbSavedStyle = saved;
    lbImg.dataset.chathubLbRepaired = '1';

    lbImg.style.setProperty('position', 'fixed', 'important');
    lbImg.style.setProperty('top', '50%', 'important');
    lbImg.style.setProperty('left', '50%', 'important');
    lbImg.style.setProperty('right', 'auto', 'important');
    lbImg.style.setProperty('bottom', 'auto', 'important');
    lbImg.style.setProperty('transform', 'translate(-50%, -50%)', 'important');
    lbImg.style.setProperty('margin', '0', 'important');
    lbImg.style.setProperty('max-width', 'calc(100vw - 96px)', 'important');
    lbImg.style.setProperty('max-height', 'calc(100vh - 132px)', 'important');
    lbImg.style.setProperty('width', 'auto', 'important');
    lbImg.style.setProperty('height', 'auto', 'important');
    lbImg.style.setProperty('object-fit', 'contain', 'important');
    lbImg.style.setProperty('z-index', '2147483640', 'important');
  }

  function closeZaloNativeLightbox() {
    const msgContainer = document.getElementById('messageViewContainer');
    const convList = document.getElementById('conversationListId');
    const closeBtns = document.querySelectorAll(
      '.image-show__close, [class*="image-show" i] [class*="close" i], [class*="media-viewer" i] [class*="close" i], .zl-modal [class*="close" i], [data-translate-title*="close" i], [title*="Đóng" i], [aria-label*="Đóng" i], [aria-label*="Close" i]'
    );
    for (let i = 0; i < closeBtns.length; i += 1) {
      const b = closeBtns[i];
      if (b.id === ZALO_DETACH_BTN_ID) continue;
      if (msgContainer && msgContainer.contains(b)) continue;
      if (convList && convList.contains(b)) continue;
      const br = b.getBoundingClientRect();
      if (br.width >= 16 && br.width <= 72 && br.height >= 16 && br.height <= 72 && br.top <= 110) {
        try {
          b.click();
          return;
        } catch {}
      }
    }
    try {
      const esc = new KeyboardEvent('keydown', {
        key: 'Escape',
        code: 'Escape',
        keyCode: 27,
        which: 27,
        bubbles: true,
        cancelable: true,
      });
      document.dispatchEvent(esc);
      window.dispatchEvent(esc);
    } catch {}
  }

  function removeZaloLightboxDetachBtn() {
    const existing = document.getElementById(ZALO_DETACH_BTN_ID);
    if (existing) {
      existing.remove();
    }
  }

  function detachZaloLightboxImage() {
    const lbImg = findZaloLightboxImage();
    if (!lbImg) return false;
    if (!dispatchZaloImagePreview(lbImg)) return false;
    restoreZaloLightboxImageStyle();
    removeZaloLightboxDetachBtn();
    closeZaloNativeLightbox();
    if (unifiedModeActive) {
      scheduleZaloOverlayYieldCheck([80, 240, 500]);
    }
    scheduleZaloLightboxDetachSync([100, 320]);
    return true;
  }

  function syncZaloLightboxDetachBtn() {
    const lbImg = findZaloLightboxImage();
    const existing = document.getElementById(ZALO_DETACH_BTN_ID);
    if (!lbImg) {
      repairZaloLightboxLayout(null);
      if (existing) existing.remove();
      updateZaloArchiveHintPill();
      updateZaloBackfillPill();
      return;
    }
    repairZaloLightboxLayout(lbImg);
    updateZaloArchiveHintPill();
    updateZaloBackfillPill();
    if (existing) return;

    const btn = document.createElement('button');
    btn.id = ZALO_DETACH_BTN_ID;
    btn.type = 'button';
    btn.textContent = '↗ Tách cửa sổ';
    btn.title = 'Tách ảnh ra cửa sổ nổi độc lập (O)';
    btn.style.cssText = [
      'position:fixed',
      'top:5px',
      'left:14px',
      'z-index:2147483646',
      'display:inline-flex',
      'align-items:center',
      'gap:6px',
      'height:28px',
      'padding:0 12px',
      'border-radius:999px',
      'border:1px solid rgba(255,255,255,0.2)',
      'background:rgba(24,26,30,0.86)',
      'color:#f9fafb',
      'font-family:-apple-system,BlinkMacSystemFont,"SF Pro Text",sans-serif',
      'font-size:12.5px',
      'font-weight:600',
      'line-height:1',
      'cursor:pointer',
      'backdrop-filter:blur(14px)',
      '-webkit-backdrop-filter:blur(14px)',
      'box-shadow:0 4px 18px rgba(0,0,0,0.38)',
      'user-select:none',
      '-webkit-user-select:none',
    ].join(';');
    btn.addEventListener(
      'click',
      (e) => {
        e.preventDefault();
        e.stopPropagation();
        e.stopImmediatePropagation();
        detachZaloLightboxImage();
      },
      true
    );
    (document.body || document.documentElement).appendChild(btn);
  }

  let zaloLightboxDetachTimers = [];

  function clearZaloLightboxDetachTimers() {
    for (let i = 0; i < zaloLightboxDetachTimers.length; i += 1) {
      clearTimeout(zaloLightboxDetachTimers[i]);
    }
    zaloLightboxDetachTimers = [];
  }

  function scheduleZaloLightboxDetachSync(delays) {
    clearZaloLightboxDetachTimers();
    const list = Array.isArray(delays) ? delays : [delays];
    for (let i = 0; i < list.length; i += 1) {
      zaloLightboxDetachTimers.push(
        setTimeout(() => {
          syncZaloLightboxDetachBtn();
        }, list[i])
      );
    }
  }

  // Intercept normal chat photo clicks (PA 3+) and open non-Zalo links in the user's default browser.
  document.addEventListener(
    'click',
    (event) => {
      if (
        event.target instanceof Element &&
        event.target.closest(
          `#${ZALO_DETACH_BTN_ID}, #${ZALO_ARCHIVE_HINT_PILL_ID}, #${ZALO_BACKFILL_PILL_ID}`
        )
      ) {
        return;
      }

      if (
        event.button === 0 &&
        !event.altKey &&
        !event.metaKey &&
        !event.ctrlKey &&
        !event.shiftKey &&
        !isZaloAuthScreen()
      ) {
        const chatImg = findClickedZaloChatImage(event);
        if (chatImg && isDetachableZaloChatImage(chatImg, event)) {
          if (dispatchZaloImagePreview(chatImg)) {
            event.preventDefault();
            event.stopPropagation();
            event.stopImmediatePropagation();
            return;
          }
        }
        const bgPhoto = findClickedZaloBgPhoto(event);
        if (bgPhoto) {
          sendIpc({ action: 'open_image_preview', url: bgPhoto.url });
          event.preventDefault();
          event.stopPropagation();
          event.stopImmediatePropagation();
          return;
        }
      }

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
    const titleObserver = new MutationObserver(() => {
      convListUnreadDirty = true;
      syncUnreadCount();
      scheduleZaloDomNotifyCheck(400);
    });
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

  // ---------------------------------------------------------------------------
  // Unified Inbox Integration (Active-Only Diffed Scraping + Lightbox Auto-Yield)
  // ---------------------------------------------------------------------------
  let unifiedScrapeTimer = null;
  let unifiedPollTimer = null;
  let convListObserver = null;
  let observedConvListEl = null;
  let lastUnifiedFingerprint = '';
  let lastOverlayYielded = false;
  let lastZaloUserInputTs = 0;
  let zaloScrollResetCount = 0;

  const ZALO_TIME_RE =
    /^(?:vài\s+giây|vừa\s+xong|hôm\s+qua|hôm\s+nay|just\s+now|now|yesterday|today|\d+\s*(?:giây|phút|phut|giờ|gio|ngày|ngay|tuần|tuan|tháng|thang|năm|nam|secs?|seconds?|mins?|minutes?|hrs?|hours?|days?|wks?|weeks?|mos?|months?|yrs?|years?|s|m|p|h|g|d|w|y)|\d{1,2}:\d{2}|\d{1,2}\/\d{1,2}(?:\/\d{2,4})?|t[2-7]|cn)(?:\s+(?:trước|truoc|ago))?$/i;
  const ZALO_PROMO_RE = /(?:zbusiness|nâng\s+cấp\s+ngay|ưu\s+đãi\s+sắp\s+kết\s+thúc)/i;

  function markZaloUserInput() {
    lastZaloUserInputTs = performance.now();
  }
  window.addEventListener('keydown', markZaloUserInput, { capture: true, passive: true });
  window.addEventListener('input', markZaloUserInput, { capture: true, passive: true });

  const ZALO_PIN_TOKEN_RE = /(?:^|[-_\s])(?:pin|pinned|fa-pin|icon-pin|ic-pin)(?:$|[-_\s])/i;

  function hasZaloPinMarker(rowEl) {
    const candidates = rowEl.querySelectorAll('[class*="pin" i], [data-id*="pin" i]');
    for (let i = 0; i < candidates.length; i += 1) {
      const node = candidates[i];
      const cls = node.getAttribute('class') || '';
      const dataId = node.getAttribute('data-id') || '';
      if (ZALO_PIN_TOKEN_RE.test(cls) || ZALO_PIN_TOKEN_RE.test(dataId)) {
        return true;
      }
    }
    return false;
  }

  function normalizeZaloTitleKey(title) {
    return (title || '').trim().toLowerCase().replace(/\s+/g, ' ');
  }

  function isZaloAuthScreen() {
    if (/\/login|id\.zalo\.me/i.test(window.location.href)) return true;
    if (document.getElementById('contact-search-input')) return false;
    return Boolean(
      document.querySelector(
        '.qrcode, [class*="qr-code" i], [class*="login-page" i], [data-translate-inner*="STR_LOGIN" i]'
      )
    );
  }

  function findZaloConversationListRoot() {
    const byId = document.getElementById('conversationListId');
    if (byId && byId.isConnected) return byId;
    const chatListPane = findZaloChatListPane(cachedZaloRailEl);
    if (chatListPane && chatListPane.isConnected) {
      const candidate = chatListPane.querySelector(
        '[id*="conversationList" i], [class*="conv-list" i], [class*="ReactVirtualized__Grid"], [role="list"], [role="grid"]'
      );
      if (candidate) return candidate;
      return chatListPane;
    }
    return null;
  }

  function addUniqueRow(rows, seen, el, rect) {
    if (seen.has(el)) return;
    for (let j = 0; j < rows.length; j += 1) {
      const prev = rows[j].el;
      if (prev.contains(el) || el.contains(prev)) {
        return;
      }
    }
    seen.add(el);
    rows.push({ el, rect });
  }

  function collectZaloConversationRows(root) {
    if (!root) return [];
    const pane = findZaloChatListPane(cachedZaloRailEl) || root;
    const paneRect = pane.getBoundingClientRect();
    const searchEl = document.querySelector(
      '#contact-search-input, input[placeholder*="Tìm kiếm" i], input[placeholder*="Search" i]'
    );
    const headerBottom = searchEl
      ? Math.max(40, searchEl.getBoundingClientRect().bottom + 16)
      : 48;
    const minRowWidth = Math.max(160, Math.min(260, paneRect.width * 0.65));

    const seen = new Set();
    const rows = [];

    // Strategy 1: Known Zalo conversation item selectors.
    const primary = root.querySelectorAll(
      '.msg-item, .chat-item, [id^="conv-item-"], [id^="msg-item-"], [id^="friend-item-"], [data-id*="Conv" i], [data-id*="MsgItem" i], [class*="conv-item" i], [class*="msg-item" i], [role="listitem"]'
    );
    for (let i = 0; i < primary.length && rows.length < 40; i += 1) {
      const el = primary[i];
      if (!(el instanceof Element)) continue;
      const cls = typeof el.className === 'string' ? el.className : '';
      if (/conv-item-(?:title|body|content|avatar|message)|msg-item-(?:title|body|avatar)/i.test(cls)) {
        continue;
      }
      const r = el.getBoundingClientRect();
      if (r.height < 46 || r.height > 116 || r.width < minRowWidth) continue;
      if (r.top < headerBottom - 16 || r.top > window.innerHeight + 360) continue;
      if (searchEl && el.contains(searchEl)) continue;
      addUniqueRow(rows, seen, el, r);
    }

    // Strategy 2 (Class-agnostic geometric fallback): climb from avatar images/badges inside
    // the chat list column to each ~52-112px tall full-width row container.
    if (rows.length === 0) {
      const searchScope = pane && pane.isConnected ? pane : root;
      const avatarAnchors = searchScope.querySelectorAll(
        'img[src^="https://"], .zavatar, [class*="avatar" i], canvas'
      );
      const limit = Math.min(avatarAnchors.length, 160);
      for (let i = 0; i < limit && rows.length < 40; i += 1) {
        const av = avatarAnchors[i];
        const ar = av.getBoundingClientRect();
        if (ar.width < 18 || ar.width > 76 || ar.height < 18 || ar.height > 76) continue;
        if (ar.left > paneRect.left + 96) continue;
        if (ar.top < headerBottom - 8 || ar.top > window.innerHeight + 360) continue;

        let cur = av.parentElement;
        let best = null;
        let bestRect = null;
        let depth = 0;
        while (cur && cur !== searchScope && cur !== document.body && depth < 8) {
          const cr = cur.getBoundingClientRect();
          if (cr.height > 120) break;
          if (
            cr.height >= 48 &&
            cr.height <= 116 &&
            cr.width >= minRowWidth &&
            cr.top >= headerBottom - 16 &&
            (!searchEl || !cur.contains(searchEl)) &&
            (cur.textContent || '').trim().length > 0
          ) {
            best = cur;
            bestRect = cr;
          }
          cur = cur.parentElement;
          depth += 1;
        }
        if (best && bestRect) {
          addUniqueRow(rows, seen, best, bestRect);
        }
      }
    }

    rows.sort((a, b) => a.rect.top - b.rect.top);
    return rows;
  }

  function extractZaloRowInfo(rowEl, rowRect) {
    const fullText = (rowEl.textContent || '').trim();
    if (!fullText || ZALO_PROMO_RE.test(fullText)) return null;

    // Title
    let title = '';
    const titleNode = rowEl.querySelector(
      '.conv-item-title__name, [class*="conv-item-title"] [class*="name"], [class*="item-title-name"]'
    );
    if (titleNode) {
      title = (titleNode.textContent || '').replace(/\s+/g, ' ').trim();
    }

    // Time label (top-right)
    let timeLabel = '';
    const timeNode = rowEl.querySelector(
      '.conv-item-title__more, [class*="conv-time"], [class*="time"]'
    );
    if (timeNode) {
      const candidate = (timeNode.textContent || '').replace(/\s+/g, ' ').trim();
      if (ZALO_TIME_RE.test(candidate)) {
        timeLabel = candidate;
      }
    }

    // Snippet (bottom-left)
    let snippet = '';
    const snippetNode = rowEl.querySelector(
      '.conv-message, [class*="conv-message"], .conv-item-body__main'
    );
    if (snippetNode) {
      snippet = (snippetNode.textContent || '').replace(/\s+/g, ' ').trim();
    }

    // Fallback text-node scan when Zalo obfuscates class names.
    if (!title || (!snippet && !timeLabel)) {
      const parts = [];
      const walker = document.createTreeWalker(rowEl, NodeFilter.SHOW_TEXT);
      let node = walker.nextNode();
      let scanned = 0;
      while (node && scanned < 60) {
        scanned += 1;
        const txt = (node.nodeValue || '').replace(/\s+/g, ' ').trim();
        if (txt && node.parentElement) {
          const pr = node.parentElement.getBoundingClientRect();
          // Skip left avatar member-count badges (e.g. "20", "73", "58") while keeping compact rows.
          const isAvatarBadgeNum = pr.left < rowRect.left + 74 && /^\d{1,3}\+?$/.test(txt);
          if (pr.width > 0 && pr.height > 0 && pr.left >= rowRect.left + 44 && !isAvatarBadgeNum) {
            parts.push({ text: txt, top: pr.top, left: pr.left, right: pr.right });
          }
        }
        node = walker.nextNode();
      }
      parts.sort((a, b) => (Math.abs(a.top - b.top) > 6 ? a.top - b.top : a.left - b.left));

      if (!title) {
        for (const p of parts) {
          if (!ZALO_TIME_RE.test(p.text) && !/^\d{1,3}\+?$/.test(p.text)) {
            title = p.text;
            break;
          }
        }
      }
      if (!timeLabel) {
        for (const p of parts) {
          if (p.right >= rowRect.right - 110 && ZALO_TIME_RE.test(p.text)) {
            timeLabel = p.text;
            break;
          }
        }
      }
      if (!snippet) {
        const lowerParts = parts
          .filter(
            (p) =>
              p.text !== title &&
              p.text !== timeLabel &&
              !(p.left >= rowRect.left + rowRect.width * 0.65 && /^\d{1,3}\+?$/.test(p.text))
          )
          .map((p) => p.text);
        snippet = lowerParts.join(' ').trim();
      }
    }

    if (!title) return null;

    // Avatar URL (pick first https image in the left avatar column).
    let avatarUrl = null;
    const imgs = rowEl.querySelectorAll('img[src]');
    for (let i = 0; i < imgs.length; i += 1) {
      const img = imgs[i];
      const src = img.getAttribute('src') || '';
      if (!src.startsWith('https://')) continue;
      const ir = img.getBoundingClientRect();
      if (ir.width >= 18 && ir.width <= 76 && ir.left <= rowRect.left + 84) {
        avatarUrl = src;
        break;
      }
    }

    const cls = typeof rowEl.className === 'string' ? rowEl.className : '';
    const unreadState = readZaloRowUnreadState(rowEl, rowRect);
    const unread = unreadState.unread;
    const unreadCount = unreadState.unreadCount;

    const muted = isZaloRowMuted(rowEl);
    const pinned = hasZaloPinMarker(rowEl);

    const cs = window.getComputedStyle(rowEl);
    const bg = cs.backgroundColor || '';
    const active =
      /\b(?:selected|active)\b/i.test(cls) ||
      rowEl.getAttribute('aria-selected') === 'true' ||
      /rgb\(\s*229\s*,\s*239\s*,\s*255\s*\)|rgb\(\s*232\s*,\s*243\s*,\s*255\s*\)/i.test(bg);

    const staticQaIdRe = /^(?:div_|btn_|tab_|conv-item$)/i;
    const elemId = rowEl.id && !staticQaIdRe.test(rowEl.id) ? rowEl.id : '';
    const convId = rowEl.getAttribute('data-conv-id') || '';
    const dataIdAttr = rowEl.getAttribute('data-id') || '';
    const dataId = dataIdAttr && !staticQaIdRe.test(dataIdAttr) ? dataIdAttr : '';
    const rawId = elemId || convId || dataId || `title:${normalizeZaloTitleKey(title)}`;

    return {
      id: rawId,
      title,
      snippet,
      time_label: timeLabel,
      avatar_url: avatarUrl,
      unread,
      unread_count: unreadCount || (unread ? 1 : 0),
      muted,
      active,
      pinned,
    };
  }

  let lastAutoTabSwitchTs = 0;

  function ensureZaloMessagesTabVisible() {
    if (isZaloAuthScreen()) return;
    if (document.getElementById('conversationListId')) return;
    const now = performance.now();
    if (now - lastAutoTabSwitchTs < 3000) return;
    const msgTabBtn = document.querySelector(
      '[data-id="div_Main_TabMsg"], [data-translate-title="STR_TAB_MESSAGE"]'
    );
    if (msgTabBtn instanceof HTMLElement) {
      lastAutoTabSwitchTs = now;
      try {
        msgTabBtn.click();
      } catch {}
    }
  }

  function attachZaloConvListObserver(root) {
    if (!root) return;
    if (!hasSyncedRailAfterListMount) {
      hasSyncedRailAfterListMount = true;
      if (isZaloRailEffectivelyHidden()) {
        syncZaloLeftRailLayout();
      }
    }
    if (observedConvListEl === root && observedConvListEl.isConnected) return;
    if (convListObserver) {
      convListObserver.disconnect();
    }
    observedConvListEl = root;
    convListUnreadDirty = true;
    convListObserver = new MutationObserver(() => {
      convListUnreadDirty = true;
      scheduleZaloUnreadSync(250);
      scheduleZaloDomNotifyCheck(400);
      scheduleZaloArchiveCapture(550);
      if (unifiedModeActive) {
        scheduleZaloUnifiedScrape(250);
      }
    });
    convListObserver.observe(root, { childList: true, subtree: true, characterData: true });
    if (zaloDomNotifyBaseline === null) {
      scheduleZaloDomNotifyCheck(500);
    }
  }

  function ensureZaloConvListObserver() {
    if (observedConvListEl && observedConvListEl.isConnected) return true;
    const byId = document.getElementById('conversationListId');
    if (byId && byId.isConnected) {
      attachZaloConvListObserver(byId);
      return true;
    }
    const candidate = findZaloConversationListRoot();
    if (candidate && candidate.isConnected) {
      const msgContainer = document.getElementById('messageViewContainer');
      if (!msgContainer || !candidate.contains(msgContainer)) {
        attachZaloConvListObserver(candidate);
        return true;
      }
    }
    return false;
  }

  // ---------------------------------------------------------------------------
  // Layer 2 Event-Driven DOM Fallback Notifications (0-idle-CPU)
  // ---------------------------------------------------------------------------
  let zaloDomNotifyBaseline = null;
  let zaloDomNotifyTimer = null;

  const ZALO_OUTGOING_SNIPPET_RE =
    /^(?:(?:bạn|you)\s*:|bạn\s+đã\s+(?:gửi|trả\s+lời|thu\s+hồi|thả|bày\s+tỏ)|you\s+(?:sent|replied|unsent|reacted))/i;
  const ZALO_STALE_TIME_RE =
    /^(?:hôm\s+qua|yesterday|t[2-7]|cn|\d{1,2}\/\d{1,2}(?:\/\d{2,4})?|\d+\s*(?:giờ|gio|ngày|ngay|tuần|tuan|tháng|thang|năm|nam|hrs?|hours?|days?|wks?|weeks?|mos?|months?|yrs?|years?|h|g|d|w|y))(?:\s+(?:trước|truoc|ago))?$/i;

  function isZaloOutgoingSnippet(snippet) {
    return ZALO_OUTGOING_SNIPPET_RE.test(String(snippet || '').trim());
  }

  function isZaloStaleTimeLabel(timeLabel) {
    const cleaned = String(timeLabel || '').trim();
    if (!cleaned) return false;
    return ZALO_STALE_TIME_RE.test(cleaned);
  }

  function trimZaloDomNotifyBaseline(map) {
    while (map.size > 80) {
      const oldestKey = map.keys().next().value;
      if (oldestKey === undefined) break;
      map.delete(oldestKey);
    }
  }

  function checkZaloDomNotifications() {
    if (isZaloAuthScreen()) {
      zaloDomNotifyBaseline = null;
      return;
    }
    if (isStepScrollingZalo) return;

    const searchInput = document.getElementById('contact-search-input');
    if (searchInput instanceof HTMLInputElement && searchInput.value.trim() !== '') {
      return;
    }
    if (inspectZaloSidebarFilterState().isFiltered) {
      return;
    }

    const root = document.getElementById('conversationListId') || findZaloConversationListRoot();
    if (!root) return;
    const rows = collectZaloConversationRows(root);
    if (rows.length === 0) return;

    // First snapshot establishes baseline only — never emit notifications on initial mount.
    if (zaloDomNotifyBaseline === null) {
      zaloDomNotifyBaseline = new Map();
      const baseLimit = Math.min(rows.length, 25);
      for (let i = 0; i < baseLimit; i += 1) {
        const info = extractZaloRowInfo(rows[i].el, rows[i].rect);
        if (!info) continue;
        zaloDomNotifyBaseline.set(info.id, {
          title: info.title,
          snippet: info.snippet,
          timeLabel: info.time_label,
          unread: info.unread,
          unreadCount: info.unread_count,
        });
      }
      trimZaloDomNotifyBaseline(zaloDomNotifyBaseline);
      return;
    }

    // Event-driven inspection of top 5 pinned rows + top 3 unpinned rows (max 8 rows total).
    const activeMeta = findActiveZaloThreadMeta();
    let pinnedChecked = 0;
    let unpinnedChecked = 0;
    for (let i = 0; i < rows.length && (pinnedChecked < 5 || unpinnedChecked < 3); i += 1) {
      const isPinned = hasZaloPinMarker(rows[i].el);
      if (isPinned) {
        if (pinnedChecked >= 5) continue;
      } else if (unpinnedChecked >= 3) {
        continue;
      }
      const info = extractZaloRowInfo(rows[i].el, rows[i].rect);
      if (!info) continue;
      if (isPinned) {
        pinnedChecked += 1;
      } else {
        unpinnedChecked += 1;
      }

      const prev = zaloDomNotifyBaseline.get(info.id);
      if (!info.muted && info.unread && !isZaloOutgoingSnippet(info.snippet)) {
        const isFreshChange = prev
          ? !prev.unread ||
            info.unread_count > prev.unreadCount ||
            (Boolean(info.snippet) && info.snippet !== prev.snippet)
          : !isZaloStaleTimeLabel(info.time_label);
        if (isFreshChange) {
          sendIpc({
            action: 'notify',
            source: 'dom',
            title: info.title,
            body: info.snippet || 'Tin nhắn mới',
            thread_id: info.id,
            active_thread_id: activeMeta.id || undefined,
            active_thread_title: activeMeta.title || undefined,
          });
        }
      }

      zaloDomNotifyBaseline.set(info.id, {
        title: info.title,
        snippet: info.snippet,
        timeLabel: info.time_label,
        unread: info.unread,
        unreadCount: info.unread_count,
      });
    }
    trimZaloDomNotifyBaseline(zaloDomNotifyBaseline);
  }

  function scheduleZaloDomNotifyCheck(delayMs) {
    if (zaloDomNotifyTimer) return;
    const wait = typeof delayMs === 'number' ? delayMs : 400;
    zaloDomNotifyTimer = setTimeout(() => {
      zaloDomNotifyTimer = null;
      checkZaloDomNotifications();
    }, wait);
  }

  const ZALO_TAB_ALL_RE = /^(?:tất\s*cả|all)$/i;
  const ZALO_TAB_FOCUSED_RE = /^(?:ưu\s*tiên|focused|priority)$/i;
  const ZALO_TAB_SUBSET_RE = /^(?:chưa\s*đọc|unread|khác|other)$/i;
  const ZALO_DEFAULT_CATEGORY_RE = /^(?:phân\s*loại|thẻ\s*phân\s*loại|categories|category|labels?)$/i;
  const ZALO_CLOSE_HINT_RE =
    /(?:close|clear|remove|delete|cancel|times|dismiss|x-circle|xoá|xóa|bỏ\s*lọc|hủy)/i;
  const ZALO_DROPDOWN_ARROW_RE = /(?:chevron|caret|angle-down|arrow-down|triangle-down|dropdown)/i;
  let lastZaloFilterResetTs = 0;
  let zaloFilterResetAttempts = 0;

  function getZaloElemClass(el) {
    if (!el) return '';
    return typeof el.className === 'string' ? el.className : el.getAttribute('class') || '';
  }

  function parseZaloCssRgba(raw) {
    const m = /^rgba?\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)(?:\s*,\s*([0-9.]+))?\s*\)$/i.exec(
      raw || ''
    );
    if (!m) return null;
    return {
      r: Number(m[1]),
      g: Number(m[2]),
      b: Number(m[3]),
      a: m[4] === undefined ? 1 : Number(m[4]),
    };
  }

  function isZaloBlueAccentColor(raw) {
    const c = parseZaloCssRgba(raw);
    if (!c || c.a < 0.6) return false;
    return c.b >= 180 && c.b - c.r >= 90 && c.b - c.g >= 35;
  }

  function isZaloTintedPillBg(raw, paneRaw) {
    const bg = parseZaloCssRgba(raw);
    if (!bg || bg.a < 0.08) return false;
    const pane = parseZaloCssRgba(paneRaw);
    if (pane && pane.a >= 0.8) {
      const diff = Math.abs(bg.r - pane.r) + Math.abs(bg.g - pane.g) + Math.abs(bg.b - pane.b);
      if (diff < 18) return false;
    }
    if (bg.r >= 245 && bg.g >= 245 && bg.b >= 245 && (!pane || pane.r >= 200)) {
      return false;
    }
    return true;
  }

  function isZaloFilterTabSelected(el) {
    let cur = el;
    for (let depth = 0; depth < 3 && cur && cur !== document.body; depth += 1) {
      const r = cur.getBoundingClientRect();
      if (depth > 0 && (r.width > 140 || r.height > 48)) break;
      const ariaSelected = cur.getAttribute('aria-selected');
      const ariaPressed = cur.getAttribute('aria-pressed');
      const dataActive = cur.getAttribute('data-active');
      if (ariaSelected === 'true' || ariaPressed === 'true' || dataActive === 'true') {
        return true;
      }
      const cls = getZaloElemClass(cur);
      if (/(?:^|[-_\s])(?:selected|active)(?:$|[-_\s])/i.test(cls)) {
        return true;
      }
      const cs = window.getComputedStyle(cur);
      const bbw = parseFloat(cs.borderBottomWidth) || 0;
      if (bbw >= 1.5 && isZaloBlueAccentColor(cs.borderBottomColor)) {
        return true;
      }
      if (depth === 0 && isZaloBlueAccentColor(cs.color)) {
        return true;
      }
      const children = cur.children;
      for (let i = 0; i < children.length; i += 1) {
        const ch = children[i];
        const cr = ch.getBoundingClientRect();
        if (cr.height >= 1 && cr.height <= 4 && cr.width >= 16) {
          const ccs = window.getComputedStyle(ch);
          if (isZaloBlueAccentColor(ccs.backgroundColor) || isZaloBlueAccentColor(ccs.borderBottomColor)) {
            return true;
          }
        }
      }
      cur = cur.parentElement;
    }
    return false;
  }

  function dispatchZaloSimpleClick(el) {
    if (!(el instanceof Element) || !el.isConnected) return false;
    const r = el.getBoundingClientRect();
    if (r.width <= 0 || r.height <= 0) return false;
    const cx = Math.round(r.left + r.width * 0.5);
    const cy = Math.round(r.top + r.height * 0.5);
    let target = el;
    if (cx >= 0 && cy >= 0 && cx < window.innerWidth && cy < window.innerHeight) {
      const hit = document.elementFromPoint(cx, cy);
      if (hit instanceof Element && (el === hit || el.contains(hit))) {
        target = hit;
      }
    }
    const common = {
      bubbles: true,
      cancelable: true,
      composed: true,
      view: window,
      screenX: cx,
      screenY: cy,
      clientX: cx,
      clientY: cy,
      button: 0,
      which: 1,
      detail: 1,
    };
    if (typeof PointerEvent === 'function') {
      target.dispatchEvent(
        new PointerEvent('pointerdown', {
          ...common,
          buttons: 1,
          pointerId: 1,
          pointerType: 'mouse',
          isPrimary: true,
        })
      );
    }
    target.dispatchEvent(new MouseEvent('mousedown', { ...common, buttons: 1 }));
    if (typeof PointerEvent === 'function') {
      target.dispatchEvent(
        new PointerEvent('pointerup', {
          ...common,
          buttons: 0,
          pointerId: 1,
          pointerType: 'mouse',
          isPrimary: true,
        })
      );
    }
    target.dispatchEvent(new MouseEvent('mouseup', { ...common, buttons: 0 }));
    target.dispatchEvent(new MouseEvent('click', { ...common, buttons: 0 }));
    return true;
  }

  function findZaloChipClearButton(chipEl, chipRect, allowIconFallback) {
    if (!chipEl) return null;
    const candidates = chipEl.querySelectorAll('button, [role="button"], i, svg, span, div, a');
    let best = null;
    let bestRight = -Infinity;

    for (let i = 0; i < candidates.length; i += 1) {
      const c = candidates[i];
      const cr = c.getBoundingClientRect();
      if (cr.width < 8 || cr.width > 32 || cr.height < 8 || cr.height > 32) continue;
      if (cr.left < chipRect.left + chipRect.width * 0.45 || cr.right > chipRect.right + 6) continue;
      const cls = getZaloElemClass(c);
      const dataId = c.getAttribute('data-id') || '';
      if (ZALO_DROPDOWN_ARROW_RE.test(cls) || ZALO_DROPDOWN_ARROW_RE.test(dataId)) continue;
      const aria = c.getAttribute('aria-label') || '';
      const title = c.getAttribute('title') || '';
      const txt = (c.textContent || '').trim();
      const hasCloseHint =
        ZALO_CLOSE_HINT_RE.test(cls) ||
        ZALO_CLOSE_HINT_RE.test(dataId) ||
        ZALO_CLOSE_HINT_RE.test(aria) ||
        ZALO_CLOSE_HINT_RE.test(title) ||
        /^[×✕✖]$/.test(txt);
      if (!hasCloseHint) continue;
      if (cr.right > bestRight || (best && best.contains(c) === false && c.contains(best))) {
        best = c;
        bestRight = cr.right;
      }
    }
    if (best) return best;
    if (!allowIconFallback) return null;

    let fallback = null;
    let fallbackRight = -Infinity;
    for (let i = 0; i < candidates.length; i += 1) {
      const c = candidates[i];
      const cr = c.getBoundingClientRect();
      if (cr.width < 8 || cr.width > 28 || cr.height < 8 || cr.height > 28) continue;
      if (cr.left < chipRect.left + chipRect.width * 0.5 || cr.right > chipRect.right + 4) continue;
      const cls = getZaloElemClass(c);
      const dataId = c.getAttribute('data-id') || '';
      if (ZALO_DROPDOWN_ARROW_RE.test(cls) || ZALO_DROPDOWN_ARROW_RE.test(dataId)) continue;
      const txt = (c.textContent || '').trim();
      if (txt !== '' && !/^[×✕✖x]$/i.test(txt)) continue;
      let target = c;
      const tag = (c.tagName || '').toLowerCase();
      if ((tag === 'svg' || tag === 'i') && c.parentElement && c.parentElement !== chipEl && chipEl.contains(c.parentElement)) {
        const pr = c.parentElement.getBoundingClientRect();
        const pTxt = (c.parentElement.textContent || '').trim();
        if (pr.width >= 8 && pr.width <= 32 && pr.height >= 8 && pr.height <= 32 && (pTxt === '' || pTxt === txt)) {
          target = c.parentElement;
        }
      }
      if (cr.right >= fallbackRight) {
        fallback = target;
        fallbackRight = cr.right;
      }
    }
    return fallback;
  }

  function inspectZaloSidebarFilterState() {
    const empty = {
      isFiltered: false,
      hasSubsetTab: false,
      hasLabelFilter: false,
      clearLabelBtn: null,
      resetTabEl: null,
      reason: '',
    };
    if (!document.body || isZaloAuthScreen()) return empty;

    const chatListPane = findZaloChatListPane(cachedZaloRailEl);
    const searchEl = document.querySelector(
      '#contact-search-input, input[placeholder*="Tìm kiếm" i], input[placeholder*="Search" i]'
    );
    if (!chatListPane || !chatListPane.isConnected || !searchEl || !searchEl.isConnected) {
      return empty;
    }

    const paneRect = chatListPane.getBoundingClientRect();
    const searchRect = searchEl.getBoundingClientRect();
    if (paneRect.width < 160 || searchRect.width <= 0 || searchRect.height <= 0) {
      return empty;
    }

    const convRoot = document.getElementById('conversationListId');
    const bandTop = searchRect.bottom - 4;
    const bandBottom = searchRect.bottom + 72;
    const bandEls = [];

    const walker = document.createTreeWalker(chatListPane, NodeFilter.SHOW_ELEMENT, {
      acceptNode(node) {
        if (!(node instanceof Element)) return NodeFilter.FILTER_SKIP;
        if (node === convRoot || node.id === 'conversationListId' || searchEl.contains(node)) {
          return NodeFilter.FILTER_REJECT;
        }
        const r = node.getBoundingClientRect();
        if (r.height > 0 && (r.top > searchRect.bottom + 84 || r.bottom < bandTop)) {
          return NodeFilter.FILTER_REJECT;
        }
        if (
          r.height >= 12 &&
          r.height <= 46 &&
          r.top >= bandTop &&
          r.bottom <= bandBottom &&
          r.left >= paneRect.left - 4 &&
          r.right <= paneRect.right + 4
        ) {
          return NodeFilter.FILTER_ACCEPT;
        }
        return NodeFilter.FILTER_SKIP;
      },
    });

    let node = walker.nextNode();
    let walked = 0;
    while (node && walked < 120) {
      walked += 1;
      bandEls.push({ el: node, rect: node.getBoundingClientRect() });
      node = walker.nextNode();
    }
    if (bandEls.length === 0) return empty;

    let allTab = null;
    let focusedTab = null;
    const subsetTabs = [];
    const allTabNodes = [];

    const climbBoundedTabContainer = (el) => {
      let cur = el;
      const baseText = (el.textContent || '').replace(/\s+/g, ' ').trim();
      for (let d = 0; d < 2 && cur.parentElement && cur.parentElement !== chatListPane; d += 1) {
        const p = cur.parentElement;
        const pr = p.getBoundingClientRect();
        const pTxt = (p.textContent || '').replace(/\s+/g, ' ').trim();
        if (pr.width > 0 && pr.width <= 140 && pr.height > 0 && pr.height <= 44 && pTxt === baseText) {
          cur = p;
        } else {
          break;
        }
      }
      return cur;
    };

    for (let i = 0; i < bandEls.length; i += 1) {
      const { el, rect } = bandEls[i];
      if (rect.width > 140) continue;
      const txt = (el.textContent || '').replace(/\s+/g, ' ').trim();
      const dataId = el.getAttribute('data-id') || '';
      if (!txt || txt.length > 24) continue;

      if (ZALO_TAB_ALL_RE.test(txt) || dataId === 'div_Tab_All') {
        const tabEl = climbBoundedTabContainer(el);
        if (!allTab) {
          allTab = tabEl;
          allTabNodes.push(tabEl);
        }
      } else if (ZALO_TAB_FOCUSED_RE.test(txt)) {
        const tabEl = climbBoundedTabContainer(el);
        if (!focusedTab) {
          focusedTab = tabEl;
          allTabNodes.push(tabEl);
        }
      } else if (
        ZALO_TAB_SUBSET_RE.test(txt) ||
        dataId === 'div_Tab_Unread' ||
        dataId === 'div_Tab_Other'
      ) {
        const tabEl = climbBoundedTabContainer(el);
        if (!subsetTabs.includes(tabEl)) {
          subsetTabs.push(tabEl);
          allTabNodes.push(tabEl);
        }
      }
    }

    const anchorTab = allTab || focusedTab || subsetTabs[0];
    if (!anchorTab) return empty;
    const anchorRect = anchorTab.getBoundingClientRect();
    const rowMidY = (anchorRect.top + anchorRect.bottom) * 0.5;
    const rowMinY = anchorRect.top - 12;
    const rowMaxY = anchorRect.bottom + 12;

    let tabsRight = paneRect.left;
    for (let i = 0; i < allTabNodes.length; i += 1) {
      const tr = allTabNodes[i].getBoundingClientRect();
      if (Math.abs((tr.top + tr.bottom) * 0.5 - rowMidY) <= 14) {
        tabsRight = Math.max(tabsRight, tr.right);
      }
    }

    let hasSubsetTab = false;
    let resetTabEl = null;
    const primaryTab = allTab || focusedTab;
    for (let i = 0; i < subsetTabs.length; i += 1) {
      if (isZaloFilterTabSelected(subsetTabs[i]) && primaryTab && !isZaloFilterTabSelected(primaryTab)) {
        hasSubsetTab = true;
        resetTabEl = primaryTab;
        break;
      }
    }

    const paneBg = window.getComputedStyle(chatListPane).backgroundColor;
    const containsAnyTab = (container) => {
      for (let i = 0; i < allTabNodes.length; i += 1) {
        if (container === allTabNodes[i] || container.contains(allTabNodes[i])) {
          return true;
        }
      }
      return false;
    };

    let hasLabelFilter = false;
    let clearLabelBtn = null;
    let labelReason = '';
    const seenChips = new Set();

    for (let i = 0; i < bandEls.length; i += 1) {
      const { el, rect } = bandEls[i];
      const midY = (rect.top + rect.bottom) * 0.5;
      if (
        Math.abs(midY - rowMidY) > 14 ||
        rect.top < rowMinY ||
        rect.bottom > rowMaxY ||
        rect.height < 16 ||
        rect.height > 40 ||
        rect.left < tabsRight - 8 ||
        rect.width < 34 ||
        rect.width > paneRect.width * 0.65 ||
        rect.right > paneRect.right - 16
      ) {
        continue;
      }
      if (containsAnyTab(el)) continue;

      const txt = (el.textContent || '').replace(/\s+/g, ' ').trim();
      if (!txt || txt.length > 48) continue;
      if (ZALO_TAB_ALL_RE.test(txt) || ZALO_TAB_FOCUSED_RE.test(txt) || ZALO_TAB_SUBSET_RE.test(txt)) {
        continue;
      }
      if (/^[.\u2026\u22ef\s]+$/.test(txt)) continue;
      if (/(?:tất\s*cả|all)/i.test(txt) && /(?:chưa\s*đọc|unread)/i.test(txt)) continue;

      // Climb to the outermost chip pill wrapper strictly within the chip slot.
      let chipEl = el;
      let cur = el;
      for (let d = 0; d < 4; d += 1) {
        const parent = cur.parentElement;
        if (!parent || parent === chatListPane || parent === document.body || parent === document.documentElement) {
          break;
        }
        if (containsAnyTab(parent)) break;
        const pr = parent.getBoundingClientRect();
        if (pr.width > paneRect.width * 0.62 || pr.height > 40) break;

        const curRect = cur.getBoundingClientRect();
        let hasMoreBtnSibling = false;
        const siblings = parent.children;
        for (let s = 0; s < siblings.length; s += 1) {
          const sib = siblings[s];
          if (sib === cur) continue;
          const sr = sib.getBoundingClientRect();
          if (sr.width > 0 && sr.left >= curRect.right + 1 && sr.right >= paneRect.right - 22) {
            hasMoreBtnSibling = true;
            break;
          }
        }
        if (hasMoreBtnSibling) break;

        const curCs = window.getComputedStyle(cur);
        const curRadius = parseFloat(curCs.borderRadius) || 0;
        const curPill = isZaloTintedPillBg(curCs.backgroundColor, paneBg) && curRadius >= 6;
        if (curPill) {
          const parentCs = window.getComputedStyle(parent);
          const parentRadius = parseFloat(parentCs.borderRadius) || 0;
          if (!isZaloTintedPillBg(parentCs.backgroundColor, paneBg) || parentRadius < 4) {
            break;
          }
        }

        cur = parent;
        chipEl = cur;
      }

      if (seenChips.has(chipEl)) continue;
      seenChips.add(chipEl);

      const chipRect = chipEl.getBoundingClientRect();
      const chipText = (chipEl.textContent || '').replace(/\s+/g, ' ').trim();
      const explicitClear = findZaloChipClearButton(chipEl, chipRect, false);
      if (explicitClear) {
        hasLabelFilter = true;
        clearLabelBtn = explicitClear;
        labelReason = `chip:${chipText}`;
        break;
      }

      const isDefaultCategoryText = ZALO_DEFAULT_CATEGORY_RE.test(chipText);
      if (!isDefaultCategoryText) {
        const chipCs = window.getComputedStyle(chipEl);
        const elCs = window.getComputedStyle(el);
        const chipCls = getZaloElemClass(chipEl);
        const hasActiveStyle =
          isZaloTintedPillBg(chipCs.backgroundColor, paneBg) ||
          isZaloBlueAccentColor(chipCs.color) ||
          isZaloBlueAccentColor(elCs.color) ||
          /(?:selected|active|filtered|chip|tag-selected|has-filter|label-selected)/i.test(chipCls);
        if (hasActiveStyle) {
          hasLabelFilter = true;
          clearLabelBtn = findZaloChipClearButton(chipEl, chipRect, true);
          labelReason = `styled_chip:${chipText}`;
          break;
        }
      }
    }

    const isFiltered = hasSubsetTab || hasLabelFilter;
    return {
      isFiltered,
      hasSubsetTab,
      hasLabelFilter,
      clearLabelBtn,
      resetTabEl,
      reason: [hasSubsetTab ? 'subset_tab' : '', labelReason].filter(Boolean).join('+'),
    };
  }

  function tryResetZaloSidebarFilters(filterState, force) {
    if (!filterState || !filterState.isFiltered) return false;
    const now = performance.now();
    if (!force) {
      if (zaloFilterResetAttempts >= 3) return false;
      if (lastZaloFilterResetTs > 0 && now - lastZaloFilterResetTs < 1200) {
        return false;
      }
    }
    let dispatched = false;
    if (filterState.clearLabelBtn && dispatchZaloSimpleClick(filterState.clearLabelBtn)) {
      dispatched = true;
    }
    if (filterState.resetTabEl && dispatchZaloSimpleClick(filterState.resetTabEl)) {
      dispatched = true;
    }
    if (dispatched) {
      lastZaloFilterResetTs = now;
      if (!force) {
        zaloFilterResetAttempts += 1;
      }
    }
    return dispatched;
  }

  function scrapeZaloThreads() {
    if (isZaloAuthScreen()) {
      return {
        status: 'auth',
        threads: [],
        diag: `auth url=${window.location.hostname} vw=${window.innerWidth} vh=${window.innerHeight}`,
      };
    }
    // Preserve Unified baseline while user has an active search query in Zalo's sidebar.
    const searchInput = document.getElementById('contact-search-input');
    if (searchInput instanceof HTMLInputElement && searchInput.value.trim() !== '') {
      return null;
    }
    const filterState = inspectZaloSidebarFilterState();
    if (filterState.isFiltered) {
      if (unifiedModeActive && !isStepScrollingZalo) {
        if (tryResetZaloSidebarFilters(filterState, false)) {
          scheduleZaloUnifiedScrape(220, true);
        }
      }
      return null;
    }
    zaloFilterResetAttempts = 0;
    const root = findZaloConversationListRoot();
    if (!root) {
      return {
        status: 'loading',
        threads: [],
        diag: `no_root search=${Boolean(searchInput)} vw=${window.innerWidth} vh=${window.innerHeight}`,
      };
    }
    attachZaloConvListObserver(root);

    if (unifiedModeActive && !isStepScrollingZalo) {
      const scroller = findZaloListScroller(root);
      if (scroller) {
        if (scroller.scrollTop > 24) {
          if (zaloScrollResetCount < 2) {
            zaloScrollResetCount += 1;
            scroller.scrollTop = 0;
            scheduleZaloUnifiedScrape(120, true);
            return null;
          }
        } else {
          zaloScrollResetCount = 0;
        }
      } else {
        zaloScrollResetCount = 0;
      }
    }

    const rows = collectZaloConversationRows(root);
    const threads = [];
    const seenIds = new Set();
    for (let i = 0; i < rows.length && threads.length < 30; i += 1) {
      const info = extractZaloRowInfo(rows[i].el, rows[i].rect);
      if (!info) continue;
      if (seenIds.has(info.id)) {
        const titleFallback = `title:${normalizeZaloTitleKey(info.title)}`;
        info.id = seenIds.has(titleFallback) ? `${titleFallback}#${i}` : titleFallback;
      }
      seenIds.add(info.id);
      threads.push(info);
    }

    return {
      status: threads.length > 0 ? 'ready' : 'loading',
      threads,
      diag: `root=${root.tagName}#${root.id || ''} rows=${rows.length} out=${threads.length} vw=${window.innerWidth} vh=${window.innerHeight}`,
    };
  }

  function hasZaloFullscreenOverlay() {
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    if (vw < 400 || vh < 300) return false;

    const chatListPane = findZaloChatListPane(cachedZaloRailEl);

    const candidates = document.querySelectorAll(
      '#image-show__thumb, .image-show, [class*="image-show" i], [class*="media-viewer" i], .zl-modal, .z-modal, [role="dialog"]'
    );
    for (let i = 0; i < candidates.length; i += 1) {
      const el = candidates[i];
      if (chatListPane && el.contains(chatListPane)) continue;
      const r = el.getBoundingClientRect();
      if (r.left <= 80 && r.width >= vw * 0.6 && r.height >= vh * 0.55) {
        return true;
      }
    }

    // Class-agnostic native hit-test: detect any full-viewport image viewer or modal covering Zalo's left column.
    if (chatListPane && chatListPane.isConnected) {
      const sr = chatListPane.getBoundingClientRect();
      if (sr.width >= 180 && sr.height >= vh * 0.5 && sr.left <= 40) {
        const probeX = Math.min(Math.max(Math.round(sr.left + 44), 24), Math.round(sr.right - 24));
        const probeY = Math.round(vh * 0.5);
        const hit = document.elementFromPoint(probeX, probeY);
        if (hit && !chatListPane.contains(hit) && !hit.contains(chatListPane)) {
          let cur = hit;
          let depth = 0;
          while (cur && cur !== document.body && cur !== document.documentElement && depth < 12) {
            if (cur.contains(chatListPane)) break;
            const r = cur.getBoundingClientRect();
            if (r.left <= 60 && r.width >= vw * 0.72 && r.height >= vh * 0.62) {
              return true;
            }
            cur = cur.parentElement;
            depth += 1;
          }
        }
      }
    }

    return false;
  }

  const nudgedZaloPopovers = new Map();

  function restoreZaloPopoverNudge(el) {
    if (!el || !el.style) return;
    const saved = nudgedZaloPopovers.get(el);
    if (saved) {
      if (saved.inlineValue) {
        el.style.setProperty('translate', saved.inlineValue, saved.inlinePriority);
      } else {
        el.style.removeProperty('translate');
      }
    } else {
      el.style.removeProperty('translate');
    }
    delete el.dataset.chathubNudgeDx;
    nudgedZaloPopovers.delete(el);
  }

  function restoreNudgedZaloPopovers() {
    for (const el of Array.from(nudgedZaloPopovers.keys())) {
      restoreZaloPopoverNudge(el);
    }
    nudgedZaloPopovers.clear();
  }

  function hasZaloFloatingPosition(el, chatListPane) {
    let cur = el;
    let depth = 0;
    while (cur && cur !== document.body && cur !== document.documentElement && depth < 4) {
      if (chatListPane && cur.contains(chatListPane)) return false;
      const pos = window.getComputedStyle(cur).position;
      if (pos === 'fixed' || pos === 'absolute') return true;
      cur = cur.parentElement;
      depth += 1;
    }
    return false;
  }

  function splitCssTranslateTokens(raw) {
    const tokens = [];
    let cur = '';
    let parenDepth = 0;
    for (let i = 0; i < raw.length; i += 1) {
      const ch = raw[i];
      if (ch === '(') {
        parenDepth += 1;
        cur += ch;
      } else if (ch === ')') {
        parenDepth = Math.max(0, parenDepth - 1);
        cur += ch;
      } else if (/\s/.test(ch) && parenDepth === 0) {
        if (cur) {
          tokens.push(cur);
          cur = '';
        }
      } else {
        cur += ch;
      }
    }
    if (cur) tokens.push(cur);
    return tokens;
  }

  function nudgeZaloPopoverElement(el, splitX, vw, vh, chatListPane, msgContainer, directTarget) {
    if (!(el instanceof Element) || !el.isConnected) return false;
    if (chatListPane && (chatListPane.contains(el) || el.contains(chatListPane))) return false;
    if (msgContainer && (msgContainer.contains(el) || el.contains(msgContainer))) {
      // Only allow true fixed/absolute overlays mounted inside messageViewContainer, never in-flow bubbles.
      const selfPos = window.getComputedStyle(el).position;
      if (selfPos !== 'fixed' && selfPos !== 'absolute') return false;
    }

    let target = el;
    if (!directTarget) {
      let cur = el.parentElement;
      let depth = 0;
      while (cur && cur !== document.body && cur !== document.documentElement && depth < 10) {
        if (chatListPane && cur.contains(chatListPane)) break;
        if (msgContainer && (cur === msgContainer || cur.contains(msgContainer))) break;
        const cr = cur.getBoundingClientRect();
        if (cr.width > 640 || cr.height > vh - 36) break;
        if (cr.width >= 48 && cr.height >= 28) {
          target = cur;
        }
        cur = cur.parentElement;
        depth += 1;
      }
    }

    if (!hasZaloFloatingPosition(target, chatListPane)) {
      if (nudgedZaloPopovers.has(target)) restoreZaloPopoverNudge(target);
      return false;
    }

    const r = target.getBoundingClientRect();
    if (r.width < 48 || r.width > 640 || r.height < 28 || r.height > vh - 36) {
      if (nudgedZaloPopovers.has(target)) restoreZaloPopoverNudge(target);
      return false;
    }

    const prevDx = parseFloat(target.dataset.chathubNudgeDx || '0') || 0;
    const baseLeft = r.left - prevDx;
    const baseRight = r.right - prevDx;

    if (baseLeft >= splitX + 2 || baseLeft < -120 || baseRight <= 16) {
      if (prevDx !== 0 || nudgedZaloPopovers.has(target)) {
        restoreZaloPopoverNudge(target);
      }
      return false;
    }

    const needed = Math.ceil(splitX + 12 - baseLeft);
    const maxShift = Math.max(0, Math.floor(vw - 12 - baseRight));
    const nextDx = Math.min(440, Math.min(needed, maxShift));
    if (nextDx <= 0) {
      if (prevDx !== 0 || nudgedZaloPopovers.has(target)) {
        restoreZaloPopoverNudge(target);
      }
      return false;
    }

    let saved = nudgedZaloPopovers.get(target);
    if (!saved) {
      const cs = window.getComputedStyle(target);
      const compTranslate = cs.translate && cs.translate !== 'none' ? cs.translate.trim() : '';
      const tokens = compTranslate ? splitCssTranslateTokens(compTranslate) : [];
      saved = {
        inlineValue: target.style.getPropertyValue('translate'),
        inlinePriority: target.style.getPropertyPriority('translate'),
        baseX: tokens[0] || '',
        baseY: tokens[1] || '0px',
      };
      nudgedZaloPopovers.set(target, saved);
    }

    if (nextDx !== prevDx) {
      const xExpr = saved.baseX ? `calc(${saved.baseX} + ${nextDx}px)` : `${nextDx}px`;
      target.dataset.chathubNudgeDx = String(nextDx);
      target.style.setProperty('translate', `${xExpr} ${saved.baseY}`, 'important');
    }
    return true;
  }

  function nudgeZaloOverhangingPopovers() {
    if (!unifiedModeActive || lastOverlayYielded) return;
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    if (vw < 600 || vh < 320) return;

    const chatListPane = findZaloChatListPane(cachedZaloRailEl);
    if (!chatListPane || !chatListPane.isConnected) return;
    const splitX = Math.round(chatListPane.getBoundingClientRect().right);
    if (splitX < 180 || splitX > 560) return;

    const msgContainer = document.getElementById('messageViewContainer');

    for (const el of Array.from(nudgedZaloPopovers.keys())) {
      if (!el || !el.isConnected) {
        nudgedZaloPopovers.delete(el);
      } else {
        nudgeZaloPopoverElement(el, splitX, vw, vh, chatListPane, msgContainer, true);
      }
    }

    const popovers = document.querySelectorAll(
      '[role="dialog"], [role="menu"], [role="listbox"], .zl-popover, [class*="popover" i], [class*="context-menu" i], [class*="mention" i]'
    );
    for (let i = 0; i < popovers.length; i += 1) {
      nudgeZaloPopoverElement(popovers[i], splitX, vw, vh, chatListPane, msgContainer);
    }

    const probeX = Math.max(20, splitX - 14);
    const probeYs = [vh - 90, vh - 170, vh - 270, vh - 380, Math.round(vh * 0.35)];
    for (let i = 0; i < probeYs.length; i += 1) {
      const py = probeYs[i];
      if (py < 24 || py > vh - 24) continue;
      const hit = document.elementFromPoint(probeX, py);
      if (hit && !chatListPane.contains(hit)) {
        nudgeZaloPopoverElement(hit, splitX, vw, vh, chatListPane, msgContainer);
      }
    }
  }

  function checkZaloOverlayYield() {
    const yielded = unifiedModeActive ? hasZaloFullscreenOverlay() : false;
    if (yielded !== lastOverlayYielded) {
      lastOverlayYielded = yielded;
      sendIpc({ action: 'overlay_yield', yielded });
    }
    if (unifiedModeActive && !yielded) {
      nudgeZaloOverhangingPopovers();
    }
  }

  let isStepScrollingZalo = false;
  let zaloStepScroller = null;
  let zaloOpenThreadSeq = 0;
  let zaloOpenThreadTimer = null;
  let zaloRestoreScrollTimer = null;
  let unifiedScrapeBypassQuiet = false;

  function cancelZaloStepScroll(restoreTop) {
    if (zaloOpenThreadTimer) {
      clearTimeout(zaloOpenThreadTimer);
      zaloOpenThreadTimer = null;
    }
    if (zaloRestoreScrollTimer) {
      clearTimeout(zaloRestoreScrollTimer);
      zaloRestoreScrollTimer = null;
    }
    if (restoreTop && zaloStepScroller && zaloStepScroller.isConnected && zaloStepScroller.scrollTop > 0) {
      zaloStepScroller.scrollTop = 0;
    }
    zaloStepScroller = null;
    isStepScrollingZalo = false;
  }

  function pushZaloUnifiedSnapshot(force, bypassQuiet) {
    if (!unifiedModeActive || isStepScrollingZalo) return;
    const elapsed = performance.now() - lastZaloUserInputTs;
    if (!force && !bypassQuiet && lastZaloUserInputTs > 0 && elapsed < 700) {
      scheduleZaloUnifiedScrape(Math.ceil(700 - elapsed) + 60);
      return;
    }
    const snapshot = scrapeZaloThreads();
    if (!snapshot) return;
    const fp = nativeStringify({ status: snapshot.status, threads: snapshot.threads });
    if (!force && fp === lastUnifiedFingerprint) return;
    lastUnifiedFingerprint = fp;
    sendIpc({
      action: 'threads_snapshot',
      status: snapshot.status,
      threads: snapshot.threads,
      query: snapshot.diag || '',
    });
  }

  function scheduleZaloUnifiedScrape(delayMs, bypassQuiet) {
    if (!unifiedModeActive) return;
    if (bypassQuiet) {
      unifiedScrapeBypassQuiet = true;
    }
    if (unifiedScrapeTimer) return;
    unifiedScrapeTimer = setTimeout(() => {
      unifiedScrapeTimer = null;
      const shouldBypass = unifiedScrapeBypassQuiet;
      unifiedScrapeBypassQuiet = false;
      pushZaloUnifiedSnapshot(false, shouldBypass);
    }, delayMs);
  }

  let zaloOverlayCheckTimers = [];

  function clearZaloOverlayCheckTimers() {
    for (let i = 0; i < zaloOverlayCheckTimers.length; i += 1) {
      clearTimeout(zaloOverlayCheckTimers[i]);
    }
    zaloOverlayCheckTimers = [];
  }

  function stopZaloUnifiedPolling() {
    cancelZaloStepScroll(true);
    unifiedScrapeBypassQuiet = false;
    zaloScrollResetCount = 0;
    zaloFilterResetAttempts = 0;
    if (unifiedScrapeTimer) {
      clearTimeout(unifiedScrapeTimer);
      unifiedScrapeTimer = null;
    }
    if (unifiedPollTimer) {
      clearInterval(unifiedPollTimer);
      unifiedPollTimer = null;
    }
    clearZaloOverlayCheckTimers();
    // Keep convListObserver alive outside Unified mode so unread badge sync & Layer 2 DOM
    // notification fallback remain event-driven with 0 idle CPU.
  }

  function scheduleZaloOverlayYieldCheck(delays) {
    if (!unifiedModeActive) return;
    clearZaloOverlayCheckTimers();
    const list = Array.isArray(delays) ? delays : [delays];
    for (let i = 0; i < list.length; i += 1) {
      zaloOverlayCheckTimers.push(
        setTimeout(() => {
          checkZaloOverlayYield();
        }, list[i])
      );
    }
  }

  document.addEventListener(
    'click',
    (event) => {
      if (
        event.target instanceof Element &&
        event.target.closest('#chathub-zalo-archive-hint-pill, #chathub-zalo-backfill-pill')
      ) {
        return;
      }
      if (
        repairedZaloLbImg &&
        repairedZaloLbImg.isConnected &&
        hasZaloFullscreenOverlay() &&
        event.clientY >= window.innerHeight - 84
      ) {
        zaloLbUserInteractedSrc =
          repairedZaloLbImg.currentSrc || repairedZaloLbImg.getAttribute('src') || '';
        restoreZaloLightboxImageStyle();
      }
      if (unifiedModeActive) scheduleZaloOverlayYieldCheck([25, 110, 260, 550]);
      scheduleZaloLightboxDetachSync([80, 260, 560]);
      const convRoot = document.getElementById('conversationListId') || findZaloConversationListRoot();
      if (convRoot && event.target instanceof Node && convRoot.contains(event.target)) {
        onZaloArchivePossibleThreadSwitch();
      }
      if (event.target instanceof Element && !isZaloAuthScreen()) {
        const msgView = document.getElementById('messageViewContainer');
        if (msgView && msgView.contains(event.target)) {
          const sendBtn = event.target.closest(
            '[data-id="btn_Chat_Send"], [data-id*="Send" i], [class*="send-msg-btn" i], [class*="btn-send" i], button, [role="button"]'
          );
          if (sendBtn && msgView.contains(sendBtn)) {
            const metaLbl = `${sendBtn.getAttribute('data-id') || ''} ${sendBtn.getAttribute('aria-label') || ''} ${sendBtn.getAttribute('title') || ''} ${typeof sendBtn.className === 'string' ? sendBtn.className : ''}`;
            const r = sendBtn.getBoundingClientRect();
            const isSendCue =
              /(?:btn_Chat_Send|send-msg-btn|btn-send|\bgửi\b|\bsend\b)/i.test(metaLbl) ||
              (r.width > 0 &&
                r.width <= 68 &&
                r.height > 0 &&
                r.height <= 68 &&
                r.bottom >= window.innerHeight - 130 &&
                r.left >= window.innerWidth * 0.45);
            if (isSendCue) {
              scheduleZaloArchiveRetries([450, 1300]);
            }
          }
        }
      }
    },
    { capture: true, passive: true }
  );
  document.addEventListener(
    'contextmenu',
    () => {
      if (unifiedModeActive) scheduleZaloOverlayYieldCheck([25, 110, 260]);
    },
    { capture: true, passive: true }
  );
  let lastZaloTriggerInputTs = 0;
  document.addEventListener(
    'input',
    (event) => {
      if (!unifiedModeActive) return;
      const inserted = typeof event.data === 'string' ? event.data : '';
      if (!inserted || !/[@/:]/.test(inserted)) return;
      const now = performance.now();
      if (now - lastZaloTriggerInputTs < 120) return;
      lastZaloTriggerInputTs = now;
      scheduleZaloOverlayYieldCheck([30, 140]);
    },
    { capture: true, passive: true }
  );
  window.addEventListener(
    'keydown',
    (event) => {
      if (
        !event.metaKey &&
        !event.ctrlKey &&
        !event.altKey &&
        !event.isComposing &&
        event.key &&
        event.key.toLowerCase() === 'o' &&
        !isZaloEditableTarget(event.target) &&
        !isZaloEditableTarget(document.activeElement)
      ) {
        if (document.getElementById(ZALO_DETACH_BTN_ID) || findZaloLightboxImage()) {
          if (detachZaloLightboxImage()) {
            event.preventDefault();
            event.stopPropagation();
            return;
          }
        }
      }
      if (event.key === 'Escape' || event.key === 'ArrowLeft' || event.key === 'ArrowRight') {
        scheduleZaloLightboxDetachSync([80, 260]);
      }
    },
    true
  );
  window.addEventListener('popstate', () => {
    scheduleZaloLightboxDetachSync([80, 260]);
  });
  window.addEventListener(
    'keydown',
    (event) => {
      if (event.key === 'Enter' && !event.shiftKey && !event.isComposing && isZaloEditableTarget(event.target)) {
        scheduleZaloArchiveCapture(550);
      }
      if (!unifiedModeActive) return;
      if (event.key === 'Escape') {
        scheduleZaloOverlayYieldCheck([60, 220]);
      } else if (event.key === 'Enter' && !event.shiftKey && !event.isComposing) {
        scheduleZaloUnifiedScrape(380, true);
      }
    },
    { capture: true, passive: true }
  );

  window.__chathubRefreshUnified = () => {
    if (unifiedModeActive) {
      pushZaloUnifiedSnapshot(false);
    }
  };

  window.__chathubSetUnifiedActive = (enabled) => {
    const next = Boolean(enabled);
    if (unifiedModeActive === next) {
      if (next) {
        zaloFilterResetAttempts = 0;
        lastZaloFilterResetTs = 0;
        pushZaloUnifiedSnapshot(true);
        checkZaloOverlayYield();
      }
      return;
    }
    unifiedModeActive = next;
    // Lock Zalo's blue left rail hidden in Unified mode; restore user's choice when leaving.
    syncZaloLeftRailLayout();

    if (unifiedModeActive) {
      stopZaloUnifiedPolling();
      zaloFilterResetAttempts = 0;
      lastZaloFilterResetTs = 0;
      tryAutoActivateZalo(true);
      ensureZaloMessagesTabVisible();
      lastUnifiedFingerprint = '';
      pushZaloUnifiedSnapshot(true);
      checkZaloOverlayYield();
      unifiedPollTimer = setInterval(() => {
        if (!unifiedModeActive) return;
        ensureZaloMessagesTabVisible();
        pushZaloUnifiedSnapshot(false);
        checkZaloOverlayYield();
      }, 2400);
    } else {
      stopZaloUnifiedPolling();
      restoreNudgedZaloPopovers();
      checkZaloOverlayYield();
    }
  };

  function isZaloRowActionControl(el, stopAt) {
    let cur = el;
    while (cur && cur !== stopAt && cur !== document.body) {
      const r = cur.getBoundingClientRect();
      const isCompact = r.width > 0 && r.width <= 48 && r.height > 0 && r.height <= 48;
      if (isCompact) {
        const tag = cur.tagName;
        const role = cur.getAttribute('role') || '';
        const cls = typeof cur.className === 'string' ? cur.className : '';
        if (
          tag === 'BUTTON' ||
          tag === 'A' ||
          role === 'button' ||
          role === 'menuitem' ||
          /\b(?:more|menu|action|mute|pin|delete|option|close)\b/i.test(cls)
        ) {
          return true;
        }
      }
      cur = cur.parentElement;
    }
    return false;
  }

  function findZaloRowClickTarget(rowEl, rowRect, expectedTitle) {
    let anchor = null;

    // 1. Prefer the conversation title element (strictly inside .conv-item / .msg-item).
    const titleNode = rowEl.querySelector(
      '.conv-item-title__name, [class*="conv-item-title"] [class*="name"], [class*="item-title-name"]'
    );
    if (titleNode instanceof HTMLElement && !isZaloRowActionControl(titleNode, rowEl)) {
      anchor = titleNode;
    }

    // 2. Fallback for obfuscated class names: locate the title text node's parent inside rowEl.
    if (!anchor) {
      const expectedKey = normalizeZaloTitleKey(expectedTitle);
      if (expectedKey) {
        const walker = document.createTreeWalker(rowEl, NodeFilter.SHOW_TEXT);
        let node = walker.nextNode();
        let scanned = 0;
        while (node && scanned < 60) {
          scanned += 1;
          const txt = normalizeZaloTitleKey(node.nodeValue || '');
          if (
            txt &&
            (txt === expectedKey || expectedKey.startsWith(txt) || txt.startsWith(expectedKey)) &&
            node.parentElement instanceof HTMLElement &&
            !isZaloRowActionControl(node.parentElement, rowEl)
          ) {
            anchor = node.parentElement;
            break;
          }
          node = walker.nextNode();
        }
      }
    }

    // 3. Fallback to inner conversation body / item wrapper.
    if (!anchor) {
      const inner = rowEl.querySelector(
        '.conv-item-body__main, .conv-message, [class*="conv-message"], .conv-item, .msg-item, .chat-item'
      );
      if (inner instanceof HTMLElement && !isZaloRowActionControl(inner, rowEl)) {
        anchor = inner;
      }
    }

    if (!anchor) {
      anchor = rowEl;
    }

    // Ensure row is inside viewport so hit-test and coordinates match a real user click.
    const liveRowRect = rowEl.getBoundingClientRect();
    if (liveRowRect.bottom <= 48 || liveRowRect.top >= window.innerHeight - 12) {
      try {
        rowEl.scrollIntoView({ block: 'nearest' });
      } catch {}
    }

    const ar = anchor.getBoundingClientRect();
    const useRect = ar.width > 0 && ar.height > 0 ? ar : rowEl.getBoundingClientRect() || rowRect;
    const cx = Math.round(useRect.left + Math.min(40, Math.max(8, useRect.width * 0.4)));
    const cy = Math.round(useRect.top + useRect.height * 0.5);

    // If Zalo layers a click-capture element or inner span at (cx, cy) inside rowEl, click it directly.
    if (cx >= 0 && cy >= 0 && cx < window.innerWidth && cy < window.innerHeight) {
      const hit = document.elementFromPoint(cx, cy);
      if (hit instanceof HTMLElement && rowEl.contains(hit) && !isZaloRowActionControl(hit, rowEl)) {
        return { target: hit, cx, cy };
      }
    }

    return { target: anchor, cx, cy };
  }

  function dispatchZaloRowActivate(rowEl, rowRect, expectedTitle) {
    const { target, cx, cy } = findZaloRowClickTarget(rowEl, rowRect, expectedTitle);
    const common = {
      bubbles: true,
      cancelable: true,
      composed: true,
      view: window,
      screenX: cx,
      screenY: cy,
      clientX: cx,
      clientY: cy,
      button: 0,
      which: 1,
      detail: 1,
    };

    if (typeof PointerEvent === 'function') {
      target.dispatchEvent(
        new PointerEvent('pointerdown', {
          ...common,
          buttons: 1,
          pointerId: 1,
          pointerType: 'mouse',
          isPrimary: true,
        })
      );
    }
    target.dispatchEvent(new MouseEvent('mousedown', { ...common, buttons: 1 }));
    if (typeof PointerEvent === 'function') {
      target.dispatchEvent(
        new PointerEvent('pointerup', {
          ...common,
          buttons: 0,
          pointerId: 1,
          pointerType: 'mouse',
          isPrimary: true,
        })
      );
    }
    target.dispatchEvent(new MouseEvent('mouseup', { ...common, buttons: 0 }));
    target.dispatchEvent(new MouseEvent('click', { ...common, buttons: 0 }));
  }

  function clickZaloRowByMatch(threadId, fallbackTitle) {
    const root = findZaloConversationListRoot();
    if (!root) return false;
    const rows = collectZaloConversationRows(root);
    const targetTitleKey = normalizeZaloTitleKey(fallbackTitle);
    const baseThreadId =
      typeof threadId === 'string' && threadId.startsWith('title:')
        ? threadId.replace(/#\d+$/, '')
        : threadId;

    let prefixMatch = null;
    for (let i = 0; i < rows.length; i += 1) {
      const info = extractZaloRowInfo(rows[i].el, rows[i].rect);
      if (!info) continue;
      const infoTitleKey = normalizeZaloTitleKey(info.title);
      const exactMatch =
        info.id === threadId ||
        info.id === baseThreadId ||
        (targetTitleKey && infoTitleKey === targetTitleKey);
      if (exactMatch) {
        try {
          dispatchZaloRowActivate(rows[i].el, rows[i].rect, info.title);
          if (unifiedModeActive && !isStepScrollingZalo) {
            scheduleZaloUnifiedScrape(320, true);
          }
          return true;
        } catch {
          return false;
        }
      }
      if (
        !prefixMatch &&
        targetTitleKey &&
        targetTitleKey.length >= 10 &&
        (infoTitleKey.startsWith(targetTitleKey) || targetTitleKey.startsWith(infoTitleKey))
      ) {
        prefixMatch = { row: rows[i], title: info.title };
      }
    }

    if (prefixMatch) {
      try {
        dispatchZaloRowActivate(prefixMatch.row.el, prefixMatch.row.rect, prefixMatch.title);
        if (unifiedModeActive && !isStepScrollingZalo) {
          scheduleZaloUnifiedScrape(320, true);
        }
        return true;
      } catch {
        return false;
      }
    }
    return false;
  }

  function findZaloListScroller(root) {
    if (!root) return null;
    if (root.scrollHeight > root.clientHeight + 20) return root;
    const divs = root.querySelectorAll('div');
    const limit = Math.min(divs.length, 40);
    for (let i = 0; i < limit; i += 1) {
      const el = divs[i];
      if (el.scrollHeight > el.clientHeight + 20 && el.clientHeight >= 160) {
        return el;
      }
    }
    return null;
  }

  window.__chathubOpenThread = (threadId, fallbackTitle) => {
    zaloOpenThreadSeq += 1;
    const seq = zaloOpenThreadSeq;
    cancelZaloStepScroll(true);

    if (!findZaloConversationListRoot()) {
      ensureZaloMessagesTabVisible();
    }
    if (clickZaloRowByMatch(threadId, fallbackTitle)) {
      return true;
    }

    // Fallback: step-scroll Zalo's virtualized conversation list to locate offscreen threads,
    // pausing Unified scraping during the sweep and restoring scrollTop = 0 afterward so top
    // Zalo threads never vanish from the Unified Inbox.
    const startStepScrollSweep = () => {
      const root = findZaloConversationListRoot();
      const scroller = findZaloListScroller(root);
      const step = scroller ? Math.max(240, Math.floor(scroller.clientHeight * 0.75)) : 0;
      const maxScroll = scroller ? Math.max(0, scroller.scrollHeight - scroller.clientHeight) : 0;
      const stops = scroller
        ? [0, step, step * 2, step * 3, step * 4].filter((pos, idx, arr) => {
            const clamped = Math.min(pos, maxScroll);
            return idx === 0 || clamped > Math.min(arr[idx - 1], maxScroll);
          })
        : [0];

      isStepScrollingZalo = true;
      zaloStepScroller = scroller;

      const finishStepScroll = (matched) => {
        if (zaloOpenThreadTimer) {
          clearTimeout(zaloOpenThreadTimer);
          zaloOpenThreadTimer = null;
        }
        const restoreDelay = matched ? 100 : 0;
        zaloRestoreScrollTimer = setTimeout(() => {
          zaloRestoreScrollTimer = null;
          if (seq !== zaloOpenThreadSeq) return;
          if (unifiedModeActive && scroller && scroller.isConnected && scroller.scrollTop > 0) {
            scroller.scrollTop = 0;
          }
          // Wait briefly for ReactVirtualized to remount the top rows before re-enabling scraping.
          zaloRestoreScrollTimer = setTimeout(() => {
            zaloRestoreScrollTimer = null;
            if (seq !== zaloOpenThreadSeq) return;
            isStepScrollingZalo = false;
            zaloStepScroller = null;
            if (unifiedModeActive) {
              scheduleZaloUnifiedScrape(60, matched);
            }
          }, 120);
        }, restoreDelay);
      };

      let idx = 0;
      const tryNextStep = () => {
        if (seq !== zaloOpenThreadSeq) return;
        if (idx >= stops.length) {
          finishStepScroll(false);
          return;
        }
        if (scroller && scroller.isConnected) {
          scroller.scrollTop = Math.min(stops[idx], maxScroll);
        }
        idx += 1;
        zaloOpenThreadTimer = setTimeout(() => {
          zaloOpenThreadTimer = null;
          if (seq !== zaloOpenThreadSeq) return;
          if (clickZaloRowByMatch(threadId, fallbackTitle)) {
            finishStepScroll(true);
          } else if (idx < stops.length) {
            tryNextStep();
          } else {
            finishStepScroll(false);
          }
        }, 90);
      };

      tryNextStep();
    };

    const filterState = inspectZaloSidebarFilterState();
    if (filterState.isFiltered && tryResetZaloSidebarFilters(filterState, true)) {
      isStepScrollingZalo = true;
      zaloOpenThreadTimer = setTimeout(() => {
        zaloOpenThreadTimer = null;
        if (seq !== zaloOpenThreadSeq) return;
        if (clickZaloRowByMatch(threadId, fallbackTitle)) {
          isStepScrollingZalo = false;
          if (unifiedModeActive) {
            scheduleZaloUnifiedScrape(120, true);
          }
          return;
        }
        startStepScrollSweep();
      }, 200);
      return true;
    }

    startStepScrollSweep();
    return true;
  };

  window.__chathubFocusSearch = (query) => {
    const searchInput = document.querySelector(
      '#contact-search-input, input[placeholder*="Tìm kiếm" i], input[placeholder*="Search" i]'
    );
    if (!(searchInput instanceof HTMLInputElement)) return false;
    try {
      searchInput.focus();
      const q = typeof query === 'string' ? query.trim() : '';
      if (q) {
        const nativeSetter = Object.getOwnPropertyDescriptor(
          HTMLInputElement.prototype,
          'value'
        )?.set;
        if (nativeSetter) {
          nativeSetter.call(searchInput, q);
        } else {
          searchInput.value = q;
        }
        searchInput.dispatchEvent(new Event('input', { bubbles: true }));
      }
      return true;
    } catch {
      return false;
    }
  };

  function scheduleUnreadPoll() {
    const delay = isTabActiveInApp ? 6000 : 10000;
    setTimeout(() => {
      syncUnreadCount();
      scheduleUnreadPoll();
    }, delay);
  }

  injectZaloPolishStyle();
  applyRootRailClass();

  let zaloOnlineRecheckTimer = null;
  window.__chathubScheduleOnlineRecheck = () => {
    if (zaloOnlineRecheckTimer) {
      clearTimeout(zaloOnlineRecheckTimer);
    }
    zaloOnlineRecheckTimer = setTimeout(() => {
      zaloOnlineRecheckTimer = null;
      notifyConnectionState();
    }, 4000);
  };

  window.addEventListener('online', notifyConnectionState);
  window.addEventListener('offline', notifyConnectionState);
  window.addEventListener(
    'resize',
    () => {
      if (isDispatchingSyntheticResize) return;
      if (isZaloRailEffectivelyHidden() && window.innerWidth < targetSidebarX + 360) {
        restoreCompensatedOffsets();
      } else if (isZaloRailEffectivelyHidden()) {
        scheduleZaloRailSync(140);
      }
      updateZaloArchiveHintPill();
      updateZaloBackfillPill();
    },
    { passive: true }
  );
  window.addEventListener('focus', () => {
    if (!isZaloAuthScreen()) {
      scheduleZaloArchiveCapture(420);
    }
  });
  // ---------------------------------------------------------------------------
  // PA 3+ Hybrid Local Archive: Event-Driven Passive Capture & Backfill (0-idle-CPU)
  // ZERO MutationObserver({ subtree: true }) on #messageViewContainer and ZERO setInterval.
  // ---------------------------------------------------------------------------
  const ZALO_ARCHIVE_CACHE_MAX = 2000;
  const ZALO_ARCHIVE_MAX_BATCH = 150;
  const ZALO_ARCHIVE_MAX_BODY_CHARS = 16000;
  const ZALO_ARCHIVE_MAX_BLOB_BYTES = 8 * 1024 * 1024;
  const ZALO_ARCHIVE_SCROLL_THROTTLE_MS = 400;

  const ZALO_ARCHIVE_RECALLED_RE =
    /(?:tin\s+nhắn\s+đã\s+được\s+thu\s+hồi|đã\s+thu\s+hồi\s+(?:một\s+)?tin\s+nhắn|message\s+(?:has\s+been\s+|was\s+)?recalled|unsent\s+a\s+message)/i;
  const ZALO_ARCHIVE_DATE_RE =
    /(?:hôm\s+nay|hôm\s+qua|today|yesterday|\d{1,2}[\/.-]\d{1,2}(?:[\/.-]\d{2,4})?|\d{4}-\d{2}-\d{2}|t[2-7]|cn|thứ\s+[2-7]|chủ\s+nhật)/i;
  const ZALO_ARCHIVE_TIME_RE = /^\d{1,2}:\d{2}(?:\s*(?:am|pm|sa|ch))?$/i;
  const ZALO_ARCHIVE_STATUS_NOISE_RE =
    /^(?:đã\s+(?:gửi|nhận|xem)|đang\s+gửi|chưa\s+gửi|sent|delivered|seen|sending|trả\s+lời|chuyển\s+tiếp|sao\s+chép|thu\s+hồi|xem\s+thêm|reply|forward|copy|more)$/i;

  let zaloArchiveMediaEnabled = true;
  let zaloArchiveExcludedKeys = new Set();
  const zaloArchiveSessionCache = new Map();
  const zaloArchiveBlobSentSet = new Set();
  let zaloArchiveCaptureTimer = null;
  let zaloArchiveCaptureDueAt = 0;
  let zaloArchiveRetryTimer = null;
  let zaloArchiveRetryGen = 0;
  let zaloArchiveLastScrollTs = 0;
  let lastReportedZaloThreadKey = '';
  let lastReportedZaloThreadTitle = '';

  let zaloThreadArchiveHint = null;
  let lastZaloDomStatsByThread = { threadId: '', visibleCount: 0, oldestMs: null };

  let zaloBackfillRunning = false;
  let zaloBackfillToken = 0;
  let zaloBackfillTimer = null;
  let zaloBackfillThreadId = '';
  let zaloBackfillCutoffMs = 0;
  let zaloBackfillScanned = 0;
  let zaloBackfillAdded = 0;
  let zaloBackfillStagnantSteps = 0;
  let zaloBackfillLastScrollHeight = 0;
  let zaloBackfillLastOldestSig = '';
  let zaloBackfillStepCount = 0;

  function setZaloArchiveCacheEntry(key, sig) {
    if (zaloArchiveSessionCache.size >= ZALO_ARCHIVE_CACHE_MAX && !zaloArchiveSessionCache.has(key)) {
      const oldest = zaloArchiveSessionCache.keys().next().value;
      if (oldest !== undefined) zaloArchiveSessionCache.delete(oldest);
    }
    zaloArchiveSessionCache.set(key, sig);
  }

  window.__chathubSetArchiveConfig = (cfg) => {
    if (!cfg || typeof cfg !== 'object') return;
    if (typeof cfg.mediaEnabled === 'boolean') {
      zaloArchiveMediaEnabled = cfg.mediaEnabled;
    }
    if (Array.isArray(cfg.excludedThreadKeys)) {
      zaloArchiveExcludedKeys = new Set(
        cfg.excludedThreadKeys
          .filter((k) => typeof k === 'string' && k.trim())
          .map((k) => k.trim())
      );
    }
  };

  function getZaloArchiveThreadMeta() {
    const meta = findActiveZaloThreadMeta();
    const cleanTitle = (meta.title || '').trim();
    const id = (meta.id || '').trim() || (cleanTitle ? `title:${normalizeZaloTitleKey(cleanTitle)}` : '');
    return { id, title: cleanTitle };
  }

  function findZaloMessageScroller() {
    const byId = document.getElementById('messageViewScroll');
    if (byId && byId.isConnected && byId.clientHeight >= 120) return byId;
    const container = document.getElementById('messageViewContainer');
    if (!container || !container.isConnected) return null;
    const preferred = container.querySelector(
      '[id*="messageViewScroll" i], [class*="message-view__scroll" i], [class*="message-view-scroll" i]'
    );
    if (preferred && preferred.clientHeight >= 120) return preferred;

    const divs = container.querySelectorAll('div');
    const limit = Math.min(divs.length, 100);
    let best = null;
    let bestH = 0;
    for (let i = 0; i < limit; i += 1) {
      const el = divs[i];
      if (el.scrollHeight > el.clientHeight + 20 && el.clientHeight >= 160) {
        const oy = window.getComputedStyle(el).overflowY;
        if ((oy === 'auto' || oy === 'scroll' || oy === 'overlay') && el.clientHeight > bestH) {
          bestH = el.clientHeight;
          best = el;
        }
      }
    }
    return best;
  }

  function parseZaloRoughDateMs(raw) {
    if (!raw || typeof raw !== 'string') return null;
    const s = raw
      .normalize('NFD')
      .replace(/[\u0300-\u036f]/g, '')
      .replace(/đ/gi, 'd')
      .toLowerCase()
      .trim();
    const now = new Date();
    let m = /(\d{4})-(\d{1,2})-(\d{1,2})/.exec(s);
    if (m) {
      return new Date(Number(m[1]), Number(m[2]) - 1, Number(m[3])).getTime();
    }
    m = /(\d{1,2})[\/.-](\d{1,2})(?:[\/.-](\d{2,4}))?/.exec(s);
    if (m) {
      const d = Number(m[1]);
      const mo = Number(m[2]);
      let y = m[3] ? Number(m[3]) : now.getFullYear();
      if (y < 100) y += 2000;
      let dt = new Date(y, mo - 1, d);
      if (!m[3] && dt.getTime() > Date.now() + 86400000) {
        dt = new Date(y - 1, mo - 1, d);
      }
      return dt.getTime();
    }
    return null;
  }

  function extractZaloMsgImage(itemEl) {
    if (!zaloArchiveMediaEnabled) return null;
    const imgs = itemEl.querySelectorAll('img');
    for (let i = 0; i < imgs.length; i += 1) {
      const img = imgs[i];
      const rect = img.getBoundingClientRect();
      if (rect.width < 64 || rect.height < 64) continue;
      if (img.complete && (img.naturalWidth < 50 || img.naturalHeight < 50)) continue;
      if (isZaloAvatarImage(img, rect)) continue;
      if (img.closest('[class*="sticker" i], [class*="emoji" i], [class*="gif" i], [class*="link-preview" i], .card--link')) {
        continue;
      }
      const src = pickBestZaloImageSrc(img);
      if (!src || ZALO_STICKER_SRC_RE.test(src)) continue;
      if (hasZaloVideoThumbnailCues(img, rect)) continue;
      if (src.startsWith('https://') && isAllowedZaloPreviewUrl(src)) {
        return { kind: 'url', value: src };
      }
      if ((src.startsWith('blob:') || src.startsWith('data:image/')) && !/^data:image\/svg/i.test(src)) {
        return { kind: 'blob', value: src };
      }
    }
    return null;
  }

  function enqueueZaloBlobArchive(blobUrl, meta, msgPayload) {
    if (zaloArchiveBlobSentSet.has(blobUrl)) return;
    if (zaloArchiveBlobSentSet.size > 400) {
      zaloArchiveBlobSentSet.clear();
    }
    zaloArchiveBlobSentSet.add(blobUrl);

    const dispatchBase64 = (b64) => {
      if (!b64 || b64.length * 0.75 > ZALO_ARCHIVE_MAX_BLOB_BYTES) return;
      sendIpc({
        action: 'archive_messages_batch',
        thread_id: meta.id,
        thread_title: meta.title,
        is_backfill: Boolean(msgPayload.is_backfill),
        captured_at_ms: Date.now(),
        tz_offset_mins: -new Date().getTimezoneOffset(),
        messages: [{ ...msgPayload.msg, media_base64: b64 }],
      });
    };

    if (blobUrl.startsWith('data:image/')) {
      const idx = blobUrl.indexOf(';base64,');
      if (idx > 0) dispatchBase64(blobUrl.slice(idx + 8));
      return;
    }

    fetch(blobUrl)
      .then((res) => res.blob())
      .then((blob) => {
        if (!blob || blob.size <= 0 || blob.size > ZALO_ARCHIVE_MAX_BLOB_BYTES) return;
        if (blob.type && /svg/i.test(blob.type)) return;
        const reader = new FileReader();
        reader.onload = () => {
          const result = typeof reader.result === 'string' ? reader.result : '';
          const idx = result.indexOf(';base64,');
          if (idx > 0) dispatchBase64(result.slice(idx + 8));
        };
        reader.readAsDataURL(blob);
      })
      .catch(() => {});
  }

  function isZaloBubbleNodeHidden(el, stopAt) {
    if (!el || !(el instanceof Element)) return true;
    const stop = stopAt || document.body;
    let cur = el;
    for (let depth = 0; cur && depth < 5; depth += 1) {
      const r = cur.getBoundingClientRect();
      const cs = window.getComputedStyle(cur);
      if (cs.display === 'none' || cs.visibility === 'hidden' || cs.opacity === '0') {
        return true;
      }
      if (
        (cs.clip && cs.clip.startsWith('rect(0')) ||
        (cs.clipPath && (cs.clipPath.includes('inset(50%') || cs.clipPath.includes('inset(100%')))
      ) {
        return true;
      }
      if (depth === 0 && (r.width <= 1 || r.height <= 1)) {
        return true;
      }
      if (r.width <= 1 && r.height <= 1 && cs.overflow === 'hidden') {
        return true;
      }
      if (cur === stop || cur === document.body) break;
      cur = cur.parentElement;
    }
    return false;
  }

  function findZaloTextBlock(el, stopAt) {
    let cur = el;
    while (cur && cur !== stopAt && cur !== document.body) {
      const tag = cur.tagName;
      if (tag === 'P' || tag === 'DIV' || tag === 'LI' || tag === 'BLOCKQUOTE') {
        return cur;
      }
      const disp = window.getComputedStyle(cur).display;
      if (disp === 'block' || disp === 'flex' || disp === 'grid' || disp === 'list-item') {
        return cur;
      }
      cur = cur.parentElement;
    }
    return stopAt || el;
  }

  function extractZaloBubbleText(itemEl) {
    // Tier 1: expanded known Zalo text selectors
    const textNodes = itemEl.querySelectorAll(
      '[data-component="message-text-content"], .text-is-message, .card--text .text, .chat-message-content .text, .text, [data-id*="txt" i], [class*="message-text" i], [class*="msg-text" i]'
    );
    const parts = [];
    const keptEls = [];
    for (let i = 0; i < textNodes.length; i += 1) {
      const el = textNodes[i];
      if (!el || !el.isConnected) continue;
      if (keptEls.some((k) => k.contains(el))) continue;
      if (isZaloTimestampNode(el, itemEl) || isZaloRowActionControl(el, itemEl)) continue;
      if (
        el.closest(
          '.message-sender-name-content, [class*="sender-name" i], .chat-item__sender, [class*="react" i], [class*="quote" i], [class*="reply-box" i], [class*="msg-action" i], button, [role="button"], [role="toolbar"]'
        )
      ) {
        continue;
      }
      if (isZaloBubbleNodeHidden(el, itemEl)) continue;
      const txt = (el.innerText || el.textContent || '').trim();
      if (!txt || ZALO_ARCHIVE_TIME_RE.test(txt) || ZALO_ARCHIVE_STATUS_NOISE_RE.test(txt)) {
        continue;
      }
      keptEls.push(el);
      if (parts.length === 0 || parts[parts.length - 1] !== txt) {
        parts.push(txt);
      }
    }
    if (parts.length > 0) {
      return parts.join('\n').trim();
    }

    // Tier 2: semantic TreeWalker fallback — captures text regardless of Zalo CSS class renames,
    // joining inline spans within the same block with spaces and distinct blocks with newlines.
    const blockLines = [];
    let currentBlock = null;
    let currentTokens = [];
    const flushBlock = () => {
      if (currentTokens.length === 0) return;
      const line = currentTokens.join(' ').replace(/\s+([,.;:!?)\]])/g, '$1').trim();
      if (line && (blockLines.length === 0 || blockLines[blockLines.length - 1] !== line)) {
        blockLines.push(line);
      }
      currentTokens = [];
    };

    const walker = document.createTreeWalker(itemEl, NodeFilter.SHOW_TEXT);
    let node = walker.nextNode();
    let scanned = 0;
    while (node && scanned < 140) {
      scanned += 1;
      const parent = node.parentElement;
      if (
        parent &&
        !parent.closest(
          'svg, script, style, time, button, [role="button"], [role="toolbar"], .message-sender-name-content, [class*="sender-name" i], .chat-item__sender, [class*="react" i], [class*="quote" i], [class*="reply-box" i], [class*="msg-action" i], [class*="status" i], [class*="send-time" i], [class*="sendtime" i], [class*="card-send-time" i], [class*="avatar" i], [class*="seen" i], [class*="like-btn" i], [class*="emoji-picker" i], [class*="badge" i]'
        ) &&
        !isZaloTimestampNode(parent, itemEl) &&
        !isZaloRowActionControl(parent, itemEl) &&
        !isZaloBubbleNodeHidden(parent, itemEl)
      ) {
        const txt = (node.nodeValue || '').replace(/\s+/g, ' ').trim();
        if (txt && !ZALO_ARCHIVE_TIME_RE.test(txt) && !ZALO_ARCHIVE_STATUS_NOISE_RE.test(txt)) {
          const pRect = parent.getBoundingClientRect();
          const isSmallCountBadge =
            /^\+?\d{1,3}$/.test(txt) &&
            (Boolean(
              parent.closest('[class*="react" i], [class*="count" i], [class*="like" i], [class*="emoji" i]')
            ) ||
              (pRect.width <= 26 &&
                pRect.height <= 22 &&
                Boolean(parent.parentElement && parent.parentElement.querySelector('img, svg'))));
          if (!isSmallCountBadge) {
            const blk = findZaloTextBlock(parent, itemEl);
            if (currentBlock && blk !== currentBlock) {
              flushBlock();
            }
            currentBlock = blk;
            if (currentTokens.length === 0 || currentTokens[currentTokens.length - 1] !== txt) {
              currentTokens.push(txt);
            }
          }
        }
      }
      node = walker.nextNode();
    }
    flushBlock();
    if (blockLines.length > 0) {
      return blockLines.join('\n').trim();
    }

    // Fallback for recalled messages
    const raw = (itemEl.innerText || itemEl.textContent || '').trim();
    if (ZALO_ARCHIVE_RECALLED_RE.test(raw)) {
      return 'Tin nhắn đã được thu hồi';
    }

    // Fallback for emoji-only bubbles (<img alt> <= 28x28)
    const imgs = itemEl.querySelectorAll('img[alt]');
    const emojiChars = [];
    for (let i = 0; i < imgs.length; i += 1) {
      const img = imgs[i];
      if (img.closest('[class*="reaction" i], [class*="avatar" i], [class*="sticker" i], button')) {
        continue;
      }
      const r = img.getBoundingClientRect();
      if (r.width <= 0 || r.height <= 0 || r.width > 28 || r.height > 28) continue;
      const alt = (img.getAttribute('alt') || '').trim();
      if (alt && alt.length <= 8 && !ZALO_ARCHIVE_STATUS_NOISE_RE.test(alt)) {
        emojiChars.push(alt);
      }
    }
    if (emojiChars.length > 0) {
      return emojiChars.join('');
    }
    return '';
  }

  function isZaloDateDividerNode(el) {
    if (!el) return false;
    const cls = typeof el.className === 'string' ? el.className : '';
    if (el.id && el.id.startsWith('bb_msg_id_')) return false;
    if (el.querySelector('[id^="bb_msg_id_"]')) return false;
    if (/\b(?:chat-date|block-date)\b/i.test(cls)) return true;
    if (/date/i.test(cls) && !/(?:message-item|chat-message|chat-item)/i.test(cls)) {
      return true;
    }
    return false;
  }

  function reportZaloActiveThreadIfChanged(force) {
    if (isZaloAuthScreen()) {
      if (lastReportedZaloThreadKey) {
        lastReportedZaloThreadKey = '';
        lastReportedZaloThreadTitle = '';
        zaloThreadArchiveHint = null;
        hideZaloArchiveHintPill();
      }
      return;
    }
    const meta = getZaloArchiveThreadMeta();
    const id = meta.id || '';
    const title = meta.title || '';
    if (!id) return;
    if (
      force ||
      id !== lastReportedZaloThreadKey ||
      (title && title !== lastReportedZaloThreadTitle)
    ) {
      const idChanged = id !== lastReportedZaloThreadKey;
      lastReportedZaloThreadKey = id;
      lastReportedZaloThreadTitle = title;
      if (idChanged) {
        zaloThreadArchiveHint = null;
        hideZaloArchiveHintPill();
      }
      sendIpc({
        action: 'active_thread_changed',
        thread_id: id,
        thread_title: title,
      });
    }
  }

  function hideZaloArchiveHintPill() {
    const el = document.getElementById(ZALO_ARCHIVE_HINT_PILL_ID);
    if (el) el.style.display = 'none';
  }

  function updateZaloArchiveHintPill() {
    if (isZaloAuthScreen() || zaloBackfillRunning || hasZaloFullscreenOverlay()) {
      hideZaloArchiveHintPill();
      return;
    }
    const hint = zaloThreadArchiveHint;
    if (!hint || !hint.threadId || !(hint.totalCount > 0)) {
      hideZaloArchiveHintPill();
      return;
    }
    const meta = getZaloArchiveThreadMeta();
    if (!meta.id || meta.id.trim() !== hint.threadId.trim()) {
      hideZaloArchiveHintPill();
      return;
    }
    const scroller = findZaloMessageScroller();
    if (!scroller || scroller.scrollTop > 48) {
      hideZaloArchiveHintPill();
      return;
    }
    const domSame = lastZaloDomStatsByThread.threadId === meta.id;
    const visibleCount = domSame ? lastZaloDomStatsByThread.visibleCount : 0;
    const domOldestMs = domSame ? lastZaloDomStatsByThread.oldestMs : null;
    const hasOlderOnDisk =
      hint.totalCount > visibleCount ||
      (typeof hint.oldestMs === 'number' &&
        typeof domOldestMs === 'number' &&
        hint.oldestMs < domOldestMs - 60000);
    if (!hasOlderOnDisk) {
      hideZaloArchiveHintPill();
      return;
    }

    const sRect = scroller.getBoundingClientRect();
    if (sRect.width < 200 || sRect.height < 120) {
      hideZaloArchiveHintPill();
      return;
    }

    let pill = document.getElementById(ZALO_ARCHIVE_HINT_PILL_ID);
    if (!pill) {
      pill = document.createElement('button');
      pill.id = ZALO_ARCHIVE_HINT_PILL_ID;
      pill.type = 'button';
      pill.addEventListener(
        'click',
        (e) => {
          e.preventDefault();
          e.stopPropagation();
          e.stopImmediatePropagation();
          const curMeta = getZaloArchiveThreadMeta();
          sendIpc({
            action: 'open_inline_archive',
            thread_id: curMeta.id || hint.threadId,
            thread_title: curMeta.title || '',
          });
        },
        true
      );
      (document.documentElement || document.body).appendChild(pill);
    }

    const dark = window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches;
    const extra = Math.max(0, hint.totalCount - visibleCount);
    pill.textContent =
      extra > 0
        ? `↑ Xem thêm ${extra} tin cũ đã lưu trên máy`
        : `↑ Xem ${hint.totalCount} tin đã lưu trên máy`;
    pill.title = 'Mở lịch sử tin nhắn đã lưu cục bộ (⌘⇧H)';
    pill.style.cssText = [
      'position:fixed',
      `left:${Math.round(sRect.left + sRect.width / 2)}px`,
      `top:${Math.round(Math.max(8, sRect.top + 8))}px`,
      'transform:translateX(-50%)',
      'z-index:2147483640',
      'display:inline-flex',
      'align-items:center',
      'justify-content:center',
      'height:30px',
      'padding:0 13px',
      'border-radius:999px',
      `border:1px solid ${dark ? 'rgba(255,255,255,0.14)' : 'rgba(15,23,42,0.12)'}`,
      `background:${dark ? 'rgba(30,33,40,0.88)' : 'rgba(255,255,255,0.92)'}`,
      `color:${dark ? '#7cb7ff' : '#0068ff'}`,
      'font-family:-apple-system,BlinkMacSystemFont,"SF Pro Text",sans-serif',
      'font-size:12px',
      'font-weight:550',
      'line-height:1',
      'cursor:pointer',
      'white-space:nowrap',
      'backdrop-filter:blur(12px)',
      '-webkit-backdrop-filter:blur(12px)',
      `box-shadow:${dark ? '0 3px 12px rgba(0,0,0,0.42)' : '0 2px 10px rgba(15,23,42,0.12)'}`,
      'user-select:none',
      '-webkit-user-select:none',
    ].join(';');
  }

  window.__chathubSetThreadArchiveHint = (hint) => {
    if (!hint || typeof hint !== 'object') {
      zaloThreadArchiveHint = null;
      hideZaloArchiveHintPill();
      return;
    }
    zaloThreadArchiveHint = {
      threadId: typeof hint.threadId === 'string' ? hint.threadId.trim() : '',
      totalCount: Number(hint.totalCount) || 0,
      oldestMs: typeof hint.oldestMs === 'number' ? hint.oldestMs : null,
    };
    updateZaloArchiveHintPill();
  };

  function updateZaloBackfillPill() {
    let pill = document.getElementById(ZALO_BACKFILL_PILL_ID);
    if (!zaloBackfillRunning) {
      if (pill) pill.remove();
      return;
    }
    if (hasZaloFullscreenOverlay()) {
      if (pill) pill.style.display = 'none';
      return;
    }
    const scroller = findZaloMessageScroller();
    const sRect = scroller ? scroller.getBoundingClientRect() : null;
    const topPx = sRect ? Math.round(Math.max(10, sRect.top + 10)) : 56;
    const dark = window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches;

    if (!pill) {
      pill = document.createElement('div');
      pill.id = ZALO_BACKFILL_PILL_ID;
      const label = document.createElement('span');
      label.dataset.role = 'label';
      const sep = document.createElement('span');
      sep.textContent = '·';
      sep.style.opacity = '0.5';
      const stopBtn = document.createElement('button');
      stopBtn.type = 'button';
      stopBtn.textContent = 'Dừng';
      stopBtn.style.cssText =
        'border:none;background:transparent;color:inherit;font:inherit;font-weight:650;cursor:pointer;padding:0 2px;text-decoration:underline;';
      stopBtn.addEventListener(
        'click',
        (e) => {
          e.preventDefault();
          e.stopPropagation();
          e.stopImmediatePropagation();
          stopZaloBackfill('stopped');
        },
        true
      );
      pill.appendChild(label);
      pill.appendChild(sep);
      pill.appendChild(stopBtn);
      (document.documentElement || document.body).appendChild(pill);
    }

    const labelEl = pill.querySelector('[data-role="label"]');
    if (labelEl) {
      labelEl.textContent = `Đang kéo tin cũ: +${zaloBackfillAdded} tin`;
    }
    pill.style.cssText = [
      'position:fixed',
      `top:${topPx}px`,
      'right:16px',
      'z-index:2147483641',
      'display:inline-flex',
      'align-items:center',
      'gap:6px',
      'height:30px',
      'padding:0 12px',
      'border-radius:999px',
      `border:1px solid ${dark ? 'rgba(255,255,255,0.16)' : 'rgba(15,23,42,0.14)'}`,
      `background:${dark ? 'rgba(26,30,38,0.92)' : 'rgba(255,255,255,0.94)'}`,
      `color:${dark ? '#f2f4f8' : '#17191e'}`,
      'font-family:-apple-system,BlinkMacSystemFont,"SF Pro Text",sans-serif',
      'font-size:12px',
      'font-weight:500',
      'line-height:1',
      'backdrop-filter:blur(12px)',
      '-webkit-backdrop-filter:blur(12px)',
      `box-shadow:${dark ? '0 3px 12px rgba(0,0,0,0.45)' : '0 2px 10px rgba(15,23,42,0.14)'}`,
      'user-select:none',
      '-webkit-user-select:none',
    ].join(';');
  }

  function captureZaloVisibleMessages(isBackfill) {
    if (isZaloAuthScreen()) {
      return { sent: 0, cachedCount: 0, totalRows: 0, oldestDateMs: null, oldestSig: '' };
    }
    const meta = getZaloArchiveThreadMeta();
    if (meta.id) {
      reportZaloActiveThreadIfChanged(false);
    }
    if (!meta.id || zaloArchiveExcludedKeys.has(meta.id)) {
      return { sent: 0, cachedCount: 0, totalRows: 0, oldestDateMs: null, oldestSig: '' };
    }
    const container = document.getElementById('messageViewContainer');
    if (!container || !container.isConnected) {
      return { sent: 0, cachedCount: 0, totalRows: 0, oldestDateMs: null, oldestSig: '' };
    }
    const scroller = findZaloMessageScroller() || container;
    const scrollerRect = scroller.getBoundingClientRect();
    const midX = scrollerRect.left + scrollerRect.width * 0.5;

    // Collect date dividers and message nodes in exact DOM document order
    const nodes = scroller.querySelectorAll(
      '.chat-date, .block-date, [class*="block-date" i], [class*="chat-date" i], [id^="bb_msg_id_"], .chat-item, [data-id*="div_ReceivedMsg"], [data-id*="div_SentMsg"], [class*="message-item" i], [class*="chat-message" i]'
    );
    if (nodes.length === 0) {
      return { sent: 0, cachedCount: 0, totalRows: 0, oldestDateMs: null, oldestSig: '' };
    }

    const handledItems = [];
    let currentDateHeader = '';
    let lastIncomingSender = meta.title || 'Zalo';
    let oldestDateMs = null;
    let oldestSig = '';
    let blobsScheduled = 0;
    let cachedCount = 0;
    let extractedMessagesCount = 0;
    const bucketCounts = new Map();
    const batch = [];

    const maxSlice = 320;
    let startIdx = 0;
    let endIdx = nodes.length;
    if (nodes.length > maxSlice) {
      if (isBackfill) {
        startIdx = 0;
        endIdx = maxSlice;
      } else {
        startIdx = nodes.length - maxSlice;
        endIdx = nodes.length;
        // Seed currentDateHeader from up to 20 nodes preceding the tail slice.
        const seedFrom = Math.max(0, startIdx - 20);
        for (let s = seedFrom; s < startIdx; s += 1) {
          const seedEl = nodes[s];
          if (!seedEl || !seedEl.isConnected || !isZaloDateDividerNode(seedEl)) continue;
          const dTxt = (seedEl.textContent || '').replace(/\s+/g, ' ').trim();
          if (dTxt && dTxt.length <= 64 && ZALO_ARCHIVE_DATE_RE.test(dTxt)) {
            currentDateHeader = dTxt;
            const rough = parseZaloRoughDateMs(dTxt);
            if (rough !== null && (oldestDateMs === null || rough < oldestDateMs)) {
              oldestDateMs = rough;
            }
          }
        }
      }
    }

    for (let i = startIdx; i < endIdx; i += 1) {
      const el = nodes[i];
      if (!el || !el.isConnected) continue;

      const cls = typeof el.className === 'string' ? el.className : '';
      if (isZaloDateDividerNode(el)) {
        const dTxt = (el.textContent || '').replace(/\s+/g, ' ').trim();
        if (dTxt && dTxt.length <= 64 && ZALO_ARCHIVE_DATE_RE.test(dTxt)) {
          currentDateHeader = dTxt;
          const rough = parseZaloRoughDateMs(dTxt);
          if (rough !== null && (oldestDateMs === null || rough < oldestDateMs)) {
            oldestDateMs = rough;
          }
        }
        continue;
      }

      // Avoid double-capturing nested .chat-item / #bb_msg_id_* wrappers
      let nested = false;
      for (let h = handledItems.length - 1; h >= Math.max(0, handledItems.length - 12); h -= 1) {
        if (handledItems[h].contains(el)) {
          nested = true;
          break;
        }
      }
      if (nested) continue;
      // If a .chat-item wraps an inner [id^="bb_msg_id_"], prefer the inner message bubble ID
      const innerMsg = el.id && el.id.startsWith('bb_msg_id_') ? el : el.querySelector('[id^="bb_msg_id_"]');
      const targetEl = innerMsg || el;
      handledItems.push(el);
      if (targetEl !== el) handledItems.push(targetEl);

      const rect = targetEl.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) continue;

      const dataId = targetEl.getAttribute('data-id') || el.getAttribute('data-id') || '';
      const rawPid =
        (targetEl.id && targetEl.id.startsWith('bb_msg_id_') && targetEl.id) ||
        (el.id && el.id.startsWith('bb_msg_id_') && el.id) ||
        targetEl.getAttribute('data-msg-id') ||
        '';
      const platformMsgId = rawPid || undefined;

      // Time label inside bubble
      let timeLabel = '';
      const timeEl = targetEl.querySelector(
        '.card-send-time, [class*="send-time" i], [class*="sendtime" i], time'
      );
      if (timeEl) {
        const tTxt = (timeEl.textContent || '').replace(/\s+/g, ' ').trim();
        if (tTxt && tTxt.length <= 24) {
          timeLabel = tTxt;
        }
      }

      let body = extractZaloBubbleText(targetEl);
      if (body.length > ZALO_ARCHIVE_MAX_BODY_CHARS) {
        body = body.slice(0, ZALO_ARCHIVE_MAX_BODY_CHARS);
      }

      const mediaFound = extractZaloMsgImage(targetEl);
      if (!body && !mediaFound) continue;
      extractedMessagesCount += 1;

      const isRecalled = ZALO_ARCHIVE_RECALLED_RE.test(body);

      const combinedCls = `${cls} ${typeof targetEl.className === 'string' ? targetEl.className : ''}`;
      const isOutgoing =
        /\bme\b|chat-item--me|is-me/i.test(combinedCls) ||
        /SentMsg/i.test(dataId) ||
        (rect.left > midX - 24 && rect.right >= scrollerRect.right - 120);

      let sender = isOutgoing ? 'Bạn' : lastIncomingSender;
      if (!isOutgoing) {
        const senderEl = el.querySelector(
          '.message-sender-name-content, [class*="sender-name" i], .chat-item__sender'
        );
        if (senderEl) {
          const sTxt = (senderEl.textContent || '').replace(/\s+/g, ' ').trim();
          if (sTxt && sTxt.length <= 64) {
            sender = sTxt;
            lastIncomingSender = sTxt;
          }
        }
      }

      const mediaKey = mediaFound ? mediaFound.value.split('?')[0] : '';
      const bucketKey = `${currentDateHeader}|${timeLabel}|${sender}|${body.slice(0, 80)}|${mediaKey}`;
      const bucketSeq = bucketCounts.get(bucketKey) || 0;
      bucketCounts.set(bucketKey, bucketSeq + 1);

      const sessionKey = platformMsgId
        ? `z:${meta.id}:pid:${platformMsgId}`
        : `z:${meta.id}:${bucketKey}:${bucketSeq}`;
      const stateSig = `${body.length}:${isRecalled ? 1 : 0}:${mediaKey}`;

      if (!oldestSig) {
        oldestSig = sessionKey;
      }
      if (zaloArchiveSessionCache.get(sessionKey) === stateSig) {
        cachedCount += 1;
        continue;
      }
      const deferredBlob = Boolean(mediaFound && mediaFound.kind === 'blob' && blobsScheduled >= 3);
      if (!deferredBlob) {
        setZaloArchiveCacheEntry(sessionKey, stateSig);
      }

      const msgObj = {
        platform_msg_id: platformMsgId,
        sender,
        is_outgoing: isOutgoing,
        body,
        raw_date_header: currentDateHeader || undefined,
        raw_time_label: timeLabel || undefined,
        bucket_seq: bucketSeq,
        media_url: mediaFound && mediaFound.kind === 'url' ? mediaFound.value : undefined,
        is_recalled: isRecalled,
      };

      if (mediaFound && mediaFound.kind === 'blob' && blobsScheduled < 3) {
        blobsScheduled += 1;
        enqueueZaloBlobArchive(mediaFound.value, meta, {
          is_backfill: isBackfill,
          msg: msgObj,
        });
      }

      batch.push(msgObj);
    }

    lastZaloDomStatsByThread = {
      threadId: meta.id,
      visibleCount: extractedMessagesCount,
      oldestMs: oldestDateMs,
    };

    if (batch.length > 0) {
      const capturedAt = Date.now();
      const tzMins = -new Date().getTimezoneOffset();
      for (let off = 0; off < batch.length; off += ZALO_ARCHIVE_MAX_BATCH) {
        sendIpc({
          action: 'archive_messages_batch',
          thread_id: meta.id,
          thread_title: meta.title,
          is_backfill: Boolean(isBackfill),
          captured_at_ms: capturedAt,
          tz_offset_mins: tzMins,
          messages: batch.slice(off, off + ZALO_ARCHIVE_MAX_BATCH),
        });
      }
    }

    updateZaloArchiveHintPill();

    return { sent: batch.length, cachedCount, totalRows: nodes.length, oldestDateMs, oldestSig };
  }

  function scheduleZaloArchiveCapture(delayMs) {
    const wait = Math.max(0, Number(delayMs) || 450);
    const dueAt = performance.now() + wait;
    if (zaloArchiveCaptureTimer) {
      if (dueAt >= zaloArchiveCaptureDueAt) {
        return;
      }
      clearTimeout(zaloArchiveCaptureTimer);
      zaloArchiveCaptureTimer = null;
    }
    zaloArchiveCaptureDueAt = dueAt;
    zaloArchiveCaptureTimer = setTimeout(() => {
      zaloArchiveCaptureTimer = null;
      zaloArchiveCaptureDueAt = 0;
      captureZaloVisibleMessages(false);
    }, wait);
  }

  function scheduleZaloArchiveRetries(offsetsMs, isStartup) {
    if (zaloArchiveRetryTimer) {
      clearTimeout(zaloArchiveRetryTimer);
      zaloArchiveRetryTimer = null;
    }
    const list = Array.isArray(offsetsMs) ? offsetsMs : [800, 1800, 3500, 6000];
    if (list.length === 0) return;
    zaloArchiveRetryGen += 1;
    const gen = zaloArchiveRetryGen;
    let idx = 0;
    let prevOffset = 0;

    const runNext = () => {
      if (gen !== zaloArchiveRetryGen || idx >= list.length) return;
      const stepIdx = idx;
      const targetOffset = Math.max(prevOffset, Number(list[idx]) || 0);
      const stepDelay = Math.max(0, targetOffset - prevOffset);
      prevOffset = targetOffset;
      idx += 1;
      zaloArchiveRetryTimer = setTimeout(() => {
        zaloArchiveRetryTimer = null;
        if (gen !== zaloArchiveRetryGen) return;

        // On the very first startup tick, defer if the sidebar hasn't mounted rows yet
        // and we only have a fallback `title:*` key so the next tick resolves the canonical ID.
        if (isStartup && stepIdx === 0) {
          const meta = getZaloArchiveThreadMeta();
          const root = document.getElementById('conversationListId') || findZaloConversationListRoot();
          const sidebarRows = root ? collectZaloConversationRows(root) : [];
          if (meta.id && meta.id.startsWith('title:') && sidebarRows.length === 0) {
            runNext();
            return;
          }
        }

        const res = captureZaloVisibleMessages(false);
        reportZaloActiveThreadIfChanged(false);
        // Never early-exit on the first 2 startup checkpoints so late-rendered bubbles are caught.
        const canEarlyExit = !isStartup || stepIdx >= 2;
        if (canEarlyExit && res.totalRows > 0 && (res.sent > 0 || res.cachedCount > 0)) {
          return;
        }
        runNext();
      }, stepDelay);
    };
    runNext();
  }

  window.__chathubFlushArchiveCapture = () => {
    if (zaloArchiveCaptureTimer) {
      clearTimeout(zaloArchiveCaptureTimer);
      zaloArchiveCaptureTimer = null;
      zaloArchiveCaptureDueAt = 0;
    }
    const res = captureZaloVisibleMessages(false);
    reportZaloActiveThreadIfChanged(true);
    return res;
  };

  function onZaloArchivePossibleThreadSwitch() {
    setTimeout(() => {
      if (zaloBackfillRunning) {
        const meta = getZaloArchiveThreadMeta();
        if (!meta.id || meta.id !== zaloBackfillThreadId) {
          stopZaloBackfill('thread_changed');
        }
      }
      reportZaloActiveThreadIfChanged(true);
      scheduleZaloArchiveRetries([350, 1100, 2400]);
    }, 140);
  }

  document.addEventListener(
    'scroll',
    (event) => {
      if (isZaloAuthScreen()) return;
      const target = event.target;
      if (!(target instanceof Element)) return;
      const container = document.getElementById('messageViewContainer');
      if (!container || !container.contains(target)) return;
      updateZaloArchiveHintPill();
      const now = performance.now();
      if (now - zaloArchiveLastScrollTs < ZALO_ARCHIVE_SCROLL_THROTTLE_MS) return;
      zaloArchiveLastScrollTs = now;
      scheduleZaloArchiveCapture(260);
    },
    { capture: true, passive: true }
  );

  document.addEventListener('visibilitychange', () => {
    if (document.hidden) {
      captureZaloVisibleMessages(false);
    } else {
      scheduleZaloArchiveCapture(450);
    }
  });

  function stopZaloBackfill(reason) {
    const wasRunning = zaloBackfillRunning;
    zaloBackfillToken += 1;
    zaloBackfillRunning = false;
    if (zaloBackfillTimer) {
      clearTimeout(zaloBackfillTimer);
      zaloBackfillTimer = null;
    }
    updateZaloBackfillPill();
    updateZaloArchiveHintPill();
    if (wasRunning) {
      sendIpc({
        action: 'archive_backfill_status',
        thread_id: zaloBackfillThreadId,
        added: zaloBackfillAdded,
        scanned: zaloBackfillScanned,
        done: true,
        reason: reason || 'stopped',
      });
    }
  }

  window.__chathubStopBackfill = () => {
    stopZaloBackfill('stopped');
  };

  window.__chathubStartBackfill = (scope) => {
    stopZaloBackfill('stopped');
    const meta = getZaloArchiveThreadMeta();
    const scroller = findZaloMessageScroller();

    if (isZaloAuthScreen() || !meta.id || !scroller) {
      sendIpc({
        action: 'archive_backfill_status',
        thread_id: meta.id || '',
        added: 0,
        scanned: 0,
        done: true,
        reason: 'not_in_chat',
      });
      return;
    }

    zaloBackfillToken += 1;
    const token = zaloBackfillToken;
    zaloBackfillRunning = true;
    zaloBackfillThreadId = meta.id;
    zaloBackfillScanned = 0;
    zaloBackfillAdded = 0;
    zaloBackfillStagnantSteps = 0;
    zaloBackfillLastScrollHeight = scroller.scrollHeight;
    zaloBackfillLastOldestSig = '';
    zaloBackfillStepCount = 0;
    hideZaloArchiveHintPill();
    updateZaloBackfillPill();

    const nowMs = Date.now();
    if (scope === '3m') {
      zaloBackfillCutoffMs = nowMs - 90 * 86400 * 1000;
    } else if (scope === '1y') {
      zaloBackfillCutoffMs = nowMs - 365 * 86400 * 1000;
    } else {
      zaloBackfillCutoffMs = 0;
    }

    const runStep = () => {
      if (!zaloBackfillRunning || token !== zaloBackfillToken) return;
      const curMeta = getZaloArchiveThreadMeta();
      if (isZaloAuthScreen() || !curMeta.id || curMeta.id !== zaloBackfillThreadId) {
        stopZaloBackfill('thread_changed');
        return;
      }
      const curScroller = findZaloMessageScroller();
      if (!curScroller) {
        stopZaloBackfill('not_in_chat');
        return;
      }

      const res = captureZaloVisibleMessages(true);
      zaloBackfillScanned += 1;
      zaloBackfillAdded += res.sent;
      zaloBackfillStepCount += 1;
      updateZaloBackfillPill();

      if (zaloBackfillCutoffMs > 0 && res.oldestDateMs !== null && res.oldestDateMs <= zaloBackfillCutoffMs) {
        stopZaloBackfill('reached_cutoff');
        return;
      }

      const curHeight = curScroller.scrollHeight;
      const unchanged =
        curScroller.scrollTop <= 12 &&
        curHeight === zaloBackfillLastScrollHeight &&
        res.oldestSig === zaloBackfillLastOldestSig &&
        res.sent === 0;
      if (unchanged) {
        zaloBackfillStagnantSteps += 1;
      } else {
        zaloBackfillStagnantSteps = 0;
      }
      zaloBackfillLastScrollHeight = curHeight;
      zaloBackfillLastOldestSig = res.oldestSig;

      if (zaloBackfillStagnantSteps >= 5 || zaloBackfillStepCount >= 2500) {
        stopZaloBackfill('reached_top');
        return;
      }

      if (zaloBackfillStepCount === 1 || zaloBackfillStepCount % 2 === 0 || res.sent > 0) {
        sendIpc({
          action: 'archive_backfill_status',
          thread_id: zaloBackfillThreadId,
          added: zaloBackfillAdded,
          scanned: zaloBackfillScanned,
          done: false,
          reason: 'running',
        });
      }

      const stepPx = Math.max(420, Math.floor(curScroller.clientHeight * 0.85));
      if (curScroller.scrollTop <= 24) {
        curScroller.scrollTop = 0;
      } else {
        curScroller.scrollTop = Math.max(0, curScroller.scrollTop - stepPx);
      }

      const jitterMs = 650 + Math.floor(Math.random() * 300);
      zaloBackfillTimer = setTimeout(runStep, jitterMs);
    };

    runStep();
  };

  window.addEventListener('load', () => {
    injectZaloPolishStyle();
    scheduleZaloRailSync(120, [450, 1200, 2500, 4500]);
    ensureZaloConvListObserver();
    syncUnreadCount();
    scheduleZaloDomNotifyCheck(1500);
    scheduleZaloArchiveRetries([800, 1800, 3500, 6000], true);
    notifyConnectionState();
    observeTitle();
    observeActivateModal();
    tryAutoActivateZalo(true);
    dismissZaloPcDownloadBanner(true);
    setTimeout(() => dismissZaloPcDownloadBanner(true), 800);
    setTimeout(() => dismissZaloPcDownloadBanner(true), 2500);
    setTimeout(() => dismissZaloPcDownloadBanner(true), 6000);
  });

  if (document.readyState !== 'loading') {
    scheduleZaloRailSync(120, [450, 1200, 2500, 4500]);
    ensureZaloConvListObserver();
    syncUnreadCount();
    scheduleZaloDomNotifyCheck(1500);
    scheduleZaloArchiveRetries([800, 1800, 3500, 6000], true);
    notifyConnectionState();
    observeTitle();
    observeActivateModal();
    tryAutoActivateZalo(true);
    dismissZaloPcDownloadBanner(true);
  } else {
    window.addEventListener(
      'DOMContentLoaded',
      () => {
        scheduleZaloRailSync(150, [500, 1400, 2600, 4800]);
        ensureZaloConvListObserver();
        syncUnreadCount();
        scheduleZaloDomNotifyCheck(1500);
        scheduleZaloArchiveRetries([800, 1800, 3500, 6000], true);
        notifyConnectionState();
        observeTitle();
        observeActivateModal();
        tryAutoActivateZalo(true);
        dismissZaloPcDownloadBanner(true);
      },
      { once: true }
    );
  }

  scheduleUnreadPoll();
})();
