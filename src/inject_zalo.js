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
      '[class*="chat-header"] [class*="title"]',
      '.header-title',
    ];
    for (let i = 0; i < headerSelectors.length; i += 1) {
      const el = document.querySelector(headerSelectors[i]);
      if (!el) continue;
      const r = el.getBoundingClientRect();
      if (r.width <= 0 || r.height <= 0 || r.top < 0 || r.top > 110) continue;
      const txt = (el.textContent || '').replace(/\s+/g, ' ').trim();
      if (txt && txt.length <= 100) {
        title = txt;
        break;
      }
    }

    const root = document.getElementById('conversationListId') || findZaloConversationListRoot();
    if (root) {
      const rows = collectZaloConversationRows(root);
      const limit = Math.min(rows.length, 30);
      for (let i = 0; i < limit; i += 1) {
        const rowEl = rows[i].el;
        const cls = typeof rowEl.className === 'string' ? rowEl.className : '';
        const bg = window.getComputedStyle(rowEl).backgroundColor || '';
        const isActive =
          /\b(?:selected|active)\b/i.test(cls) ||
          rowEl.getAttribute('aria-selected') === 'true' ||
          /rgb\(\s*229\s*,\s*239\s*,\s*255\s*\)|rgb\(\s*232\s*,\s*243\s*,\s*255\s*\)/i.test(bg);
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
  const ZALO_DURATION_TEXT_RE = /^\d{1,2}:\d{2}(?::\d{2})?$/;
  const ZALO_TIMESTAMP_HINT_RE =
    /(?:sendtime|send-time|card-send-time|message-time|timestamp|time-stamp|msg-time)/i;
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
        if (el instanceof HTMLImageElement) {
          return el;
        }
        if (isSmallZaloOverlayControl(el)) {
          return null;
        }
      }
    }

    if (!(event.target instanceof Element)) return null;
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

  function isZaloAvatarImage(img, rect) {
    if (img.closest('.zavatar, [class*="avatar" i]')) return true;
    const src = img.currentSrc || img.getAttribute('src') || '';
    if (ZALO_AVATAR_SRC_RE.test(src)) return true;
    if (Math.abs(rect.width - rect.height) <= 14 && rect.width <= 160) {
      const cs = window.getComputedStyle(img);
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

  function hasZaloVideoThumbnailCues(img, rect) {
    if (img.closest('[class*="video" i], [data-id*="Video" i]')) return true;
    let cur = img.parentElement;
    for (let depth = 0; cur && depth < 4; depth += 1) {
      const cr = cur.getBoundingClientRect();
      if (cr.width > rect.width + 100 || cr.height > rect.height + 100) break;
      if (cur.querySelector('video')) return true;
      if (
        cur.querySelector(
          '.fa-play, [class*="play-icon" i], [class*="icon-play" i], [class*="btn-play" i]'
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
          return true;
        }
      }
      cur = cur.parentElement;
    }
    return false;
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
    if (
      img.closest(
        '#conversationListId, #main-tab, #header, .header, [class*="chat-header" i], #chatInput, .chat-input, [class*="chat-input" i], [class*="preview-img-input" i], #richInput, .composer, [contenteditable="true"], [role="textbox"], .zl-modal, .z-modal, #image-show__thumb, .image-show, [class*="image-show" i], [class*="media-viewer" i], [role="dialog"], [role="menu"], [role="listbox"], .zl-popover, [class*="popover" i], [class*="context-menu" i], #chatInfo, .chat-info, [class*="chat-info" i], [id*="chatInfo" i]'
      )
    ) {
      return false;
    }
    if (event.clientY < 64) return false;
    const rect = img.getBoundingClientRect();
    if (rect.top < 64 && rect.height < 110) return false;

    // Gate 2: Minimum size gate
    if (rect.width < 90 || rect.height < 90) return false;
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
    const pickLargestFrom = (nodes) => {
      let bestImg = null;
      let bestArea = 0;
      for (let i = 0; i < nodes.length; i += 1) {
        const img = nodes[i];
        if (convList && convList.contains(img)) continue;
        if (img.closest('.zavatar, [class*="avatar" i]')) continue;
        const r = img.getBoundingClientRect();
        if (r.width < 140 || r.height < 140) continue;
        if (r.height <= 96 && r.top >= vh - 150) continue;
        if (r.right < vw * 0.18 || r.left > vw * 0.82 || r.bottom < vh * 0.14 || r.top > vh * 0.86) {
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
    const inModal = pickLargestFrom(modalImgs);
    if (inModal) return inModal;

    const allImgs = Array.from(document.querySelectorAll('img')).filter(
      (img) => (!msgContainer || !msgContainer.contains(img)) && (!convList || !convList.contains(img))
    );
    return pickLargestFrom(allImgs);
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
      if (existing) existing.remove();
      return;
    }
    if (existing) return;

    const btn = document.createElement('button');
    btn.id = ZALO_DETACH_BTN_ID;
    btn.type = 'button';
    btn.textContent = '↗ Tách cửa sổ';
    btn.title = 'Tách ảnh ra cửa sổ nổi độc lập (O)';
    btn.style.cssText = [
      'position:fixed',
      'top:14px',
      'left:50%',
      'transform:translateX(-50%)',
      'z-index:2147483646',
      'display:inline-flex',
      'align-items:center',
      'gap:6px',
      'height:32px',
      'padding:0 14px',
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
      if (event.target instanceof Element && event.target.closest(`#${ZALO_DETACH_BTN_ID}`)) {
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
    () => {
      if (unifiedModeActive) scheduleZaloOverlayYieldCheck([25, 110, 260, 550]);
      scheduleZaloLightboxDetachSync([80, 260, 560]);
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
    },
    { passive: true }
  );
  window.addEventListener('load', () => {
    injectZaloPolishStyle();
    scheduleZaloRailSync(120, [450, 1200, 2500, 4500]);
    ensureZaloConvListObserver();
    syncUnreadCount();
    scheduleZaloDomNotifyCheck(1500);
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
