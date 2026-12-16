(() => {
  'use strict';

  const IPC_TOKEN = '__IPC_TOKEN__';
  const SERVICE_ID = 'messenger';
  const MESSENGER_URL = 'https://www.facebook.com/messages/';
  const ALLOWED_PATH_RE = /^\/(messages|t|e2ee|messenger|messenger_media|messenger_e2ee|settings|encrypted_backups|secure_storage|groupcall|videocall|call|login(\.php)?|login_alerts|checkpoint|two_step_verification|two_factor|recover|auth|auth_platform|x|oidc|device|interstitial|security|nt|zero|account|common|r\.php|privacy|cookie|consent)(\/|$)/i;
  const CHAT_PATH_RE = /^\/(messages|t|e2ee)(\/|$)/i;

  // Capture native IPC + JSON references at document start before page scripts run.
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

  function isRedirectShimHost(hostname) {
    const host = (hostname || '').toLowerCase();
    return host === 'l.facebook.com' || host === 'lm.facebook.com';
  }

  function isMetaAuthHost(hostname) {
    const host = (hostname || '').toLowerCase();
    return (
      host === 'auth.meta.com' ||
      host.endsWith('.auth.meta.com') ||
      host === 'accountscenter.meta.com' ||
      host === 'accountscenter.facebook.com' ||
      host === 'accountscenter.instagram.com'
    );
  }

  function isTrustedMetaHost(hostname) {
    const host = (hostname || '').toLowerCase();
    if (isRedirectShimHost(host)) return false;
    return (
      host === 'facebook.com' ||
      host.endsWith('.facebook.com') ||
      host === 'messenger.com' ||
      host.endsWith('.messenger.com') ||
      isMetaAuthHost(host)
    );
  }

  function isMetaInfraHost(hostname) {
    const host = (hostname || '').toLowerCase();
    return (
      host === 'fbsbx.com' ||
      host.endsWith('.fbsbx.com') ||
      host === 'fbcdn.net' ||
      host.endsWith('.fbcdn.net') ||
      host === 'facebook.net' ||
      host.endsWith('.facebook.net')
    );
  }

  if (
    window.location.protocol !== 'https:' ||
    !isTrustedMetaHost(window.location.hostname)
  ) {
    return;
  }

  // ---------------------------------------------------------------------------
  // Layer 1 Native Notification Bridge (Document-Start Web Notification Shim)
  // ---------------------------------------------------------------------------
  const THREAD_PATH_RE = /^\/(?:messages\/(?:e2ee\/)?t\/|(?:e2ee\/)?t\/)/i;
  const MSG_MUTED_LABEL_RE =
    /(?:tắt\s*thông\s*báo|đã\s*tắt\s*thông\s*báo|thông\s*báo\s*đã\s*tắt|tắt\s*tiếng|tắt\s*âm|bị\s*tắt\s*thông\s*báo|muted|mute\s+notifications?|notifications?\s+(?:muted|off)|bell[-_\s]?(?:off|slash))/i;
  const MSG_NON_MUTE_ICON_LABEL_RE =
    /(?:xác\s*minh|verified|đã\s*gửi|đã\s*nhận|đang\s*gửi|chưa\s*gửi|đã\s*xem|sent|delivered|sending|seen|failed|error|cuộc\s*gọi|call|đang\s*hoạt\s*động|active|online|chưa\s*đọc|unread|menu|tùy\s*chọn|more\s+options|ghim|pinned)/i;
  const MSG_CALL_NOTIFY_RE =
    /(?:đang\s*gọi|cuộc\s*gọi|is\s+calling|incoming\s+call|video\s+call|audio\s+call)/i;
  const MSG_OUTGOING_SNIPPET_RE =
    /^(?:(?:bạn|you)\s*:|bạn\s+đã\s+(?:gửi|trả\s+lời|bày\s+tỏ|gọi|thả|thu\s+hồi)|you\s+(?:sent|replied|reacted|called|unsent)|đã\s+gửi\s+|sent\s+\d)/i;

  function normalizeThreadPath(rawPath) {
    const p = String(rawPath || '').trim();
    if (!p || p === '/') return p;
    return p.replace(/\/+$/, '');
  }

  function extractMessengerThreadPathFromValue(raw) {
    if (typeof raw !== 'string') return '';
    const trimmed = raw.trim();
    if (!trimmed) return '';
    try {
      const parsed = new URL(trimmed, window.location.origin);
      if (THREAD_PATH_RE.test(parsed.pathname)) {
        return normalizeThreadPath(parsed.pathname);
      }
    } catch {}
    const direct = /\/(?:messages\/(?:e2ee\/)?t\/|(?:e2ee\/)?t\/)[^/?#\s]+/i.exec(trimmed);
    if (direct) {
      return normalizeThreadPath(direct[0]);
    }
    return '';
  }

  function normalizeMessengerTitleKey(raw) {
    return String(raw || '')
      .trim()
      .toLowerCase()
      .replace(/\s+/g, ' ');
  }

  function readQuickLinkTitle(linkEl) {
    if (!linkEl) return '';
    const walker = document.createTreeWalker(linkEl, NodeFilter.SHOW_TEXT);
    let node = walker.nextNode();
    let scanned = 0;
    while (node && scanned < 24) {
      scanned += 1;
      const txt = (node.nodeValue || '').replace(/\s+/g, ' ').trim();
      if (txt && txt !== '·' && txt !== '•' && txt !== '–' && txt !== '-') {
        const parent = node.parentElement;
        if (parent && !parent.closest('button, [role="button"], svg')) {
          return txt;
        }
      }
      node = walker.nextNode();
    }
    return '';
  }

  const MSG_GENERIC_HEADER_RE = /^(?:messenger|chats?|đoạn\s+chat|messages?)$/i;

  function findBestMessengerMainEl() {
    if (patchedMainEl && patchedMainEl.isConnected) {
      const pr = patchedMainEl.getBoundingClientRect();
      if (pr.width >= 200 && pr.height >= 140) {
        return patchedMainEl;
      }
    }
    const candidates = document.querySelectorAll('div[role="main"], [role="main"], main');
    let best = null;
    let bestArea = 0;
    for (let i = 0; i < candidates.length; i += 1) {
      const el = candidates[i];
      if (!el || !el.isConnected) continue;
      const r = el.getBoundingClientRect();
      if (r.width < 200 || r.height < 140) continue;
      const area = r.width * r.height;
      if (area > bestArea) {
        bestArea = area;
        best = el;
      }
    }
    return best || document.querySelector('div[role="main"]');
  }

  function getActiveMessengerThreadMeta() {
    let id = THREAD_PATH_RE.test(window.location.pathname)
      ? normalizeThreadPath(window.location.pathname)
      : '';
    let title = '';

    if (document.readyState !== 'loading' && isChatPath(window.location.pathname)) {
      const mainEl = findBestMessengerMainEl();
      if (mainEl) {
        const mainRect = mainEl.getBoundingClientRect();
        const bannerOffset =
          typeof getKeptTopBannerOffset === 'function' ? getKeptTopBannerOffset() : 0;
        const maxHeaderTop = Math.max(120, mainRect.top + 116, bannerOffset + 116);
        const minHeaderTop = Math.max(-4, mainRect.top - 8);
        const headerCandidates = mainEl.querySelectorAll(
          'h1, h2, h3, [role="heading"], a[href]'
        );
        const limit = Math.min(headerCandidates.length, 40);
        for (let i = 0; i < limit; i += 1) {
          const el = headerCandidates[i];
          if (
            !el ||
            el.closest('[role="complementary"], [role="navigation"], [role="banner"], [role="alert"], [role="status"]')
          ) {
            continue;
          }
          const hrefAnchor = el.tagName === 'A' ? el : el.closest('a[href]');
          if (hrefAnchor) {
            const rawHref = hrefAnchor.getAttribute('href') || '';
            if (/(?:secure_storage|encrypted_backups|messenger_e2ee)/i.test(rawHref)) {
              continue;
            }
          }
          const rect = el.getBoundingClientRect();
          if (
            rect.width < 12 ||
            rect.height <= 0 ||
            rect.height > 56 ||
            rect.top < minHeaderTop ||
            rect.top > maxHeaderTop ||
            rect.left > mainRect.left + mainRect.width * 0.72
          ) {
            continue;
          }
          const btnEl = el.closest('button, [role="button"]');
          if (btnEl) {
            const btnRect = btnEl.getBoundingClientRect();
            if (btnRect.width <= 48 && btnRect.height <= 48) {
              continue;
            }
          }
          if (!id && el.tagName === 'A') {
            const linkPath = extractMessengerThreadPathFromValue(el.getAttribute('href') || '');
            if (linkPath) {
              id = linkPath;
            }
          }
          const txt = (el.textContent || '').replace(/\s+/g, ' ').trim();
          if (
            txt &&
            txt.length <= 100 &&
            !MSG_NOISE_TEXT_RE.test(txt) &&
            !MSG_GENERIC_HEADER_RE.test(txt)
          ) {
            title = txt;
            break;
          }
        }
      }

      const links = queryMessengerThreadLinks();
      const linkLimit = Math.min(links.length, 40);

      // When URL is still `/messages/` (no `/t/...`) while Comet auto-renders the latest
      // conversation inside `div[role="main"]`, resolve the canonical thread path from
      // the active sidebar link or matching conversation title.
      if (!id && linkLimit > 0) {
        for (let i = 0; i < linkLimit; i += 1) {
          const link = links[i];
          const row = link.closest('[role="row"]');
          const isCurrent =
            link.getAttribute('aria-current') === 'page' ||
            link.getAttribute('aria-selected') === 'true' ||
            (row && row.getAttribute('aria-selected') === 'true');
          if (!isCurrent) continue;
          const p = extractMessengerThreadPathFromValue(link.getAttribute('href') || '');
          if (p) {
            id = p;
            if (!title) {
              const lt = readQuickLinkTitle(link);
              if (lt && !MSG_GENERIC_HEADER_RE.test(lt)) title = lt;
            }
            break;
          }
        }
      }

      if (!id && title && linkLimit > 0) {
        const titleKey = normalizeMessengerTitleKey(title);
        for (let i = 0; i < linkLimit; i += 1) {
          const link = links[i];
          const lt = normalizeMessengerTitleKey(readQuickLinkTitle(link));
          if (lt && lt === titleKey) {
            const p = extractMessengerThreadPathFromValue(link.getAttribute('href') || '');
            if (p) {
              id = p;
              break;
            }
          }
        }
      }

      if (!id && title && mainEl) {
        const normTitle = normalizeMessengerTitleKey(title);
        if (normTitle) {
          id = `title:${normTitle}`;
        }
      }

      if (!title && id && THREAD_PATH_RE.test(id)) {
        for (let i = 0; i < linkLimit; i += 1) {
          try {
            const p = normalizeThreadPath(
              new URL(links[i].getAttribute('href') || '', window.location.href).pathname
            );
            if (p === id) {
              const lt = readQuickLinkTitle(links[i]);
              if (lt && !MSG_GENERIC_HEADER_RE.test(lt)) {
                title = lt;
              }
              break;
            }
          } catch {}
        }
      }
    }

    return { id, title };
  }

  function resolveMessengerThreadIdFromNotification(title, options) {
    const opts = options && typeof options === 'object' ? options : {};
    const data = opts.data && typeof opts.data === 'object' ? opts.data : {};
    const rawCandidates = [
      data.url,
      data.href,
      data.threadUrl,
      data.thread_id,
      data.threadId,
      opts.tag,
    ];
    for (let i = 0; i < rawCandidates.length; i += 1) {
      const path = extractMessengerThreadPathFromValue(rawCandidates[i]);
      if (path) return path;
    }

    if (document.readyState === 'loading') {
      return '';
    }

    // Try matching a numeric thread ID in tag/data against rendered sidebar links (preserves E2EE paths).
    let numericId = '';
    for (let i = 0; i < rawCandidates.length; i += 1) {
      const raw = rawCandidates[i];
      if (typeof raw !== 'string') continue;
      const m = /\b(\d{8,})\b/.exec(raw);
      if (m) {
        numericId = m[1];
        break;
      }
    }

    const links = queryMessengerThreadLinks();
    const limit = Math.min(links.length, 30);
    if (numericId) {
      const suffix = `/${numericId}`;
      for (let i = 0; i < limit; i += 1) {
        try {
          const p = normalizeThreadPath(
            new URL(links[i].getAttribute('href') || '', window.location.href).pathname
          );
          if (THREAD_PATH_RE.test(p) && p.endsWith(suffix)) {
            return p;
          }
        } catch {}
      }
    }

    const titleKey = normalizeMessengerTitleKey(title);
    if (titleKey) {
      for (let i = 0; i < limit; i += 1) {
        const link = links[i];
        const linkTitle = normalizeMessengerTitleKey(readQuickLinkTitle(link));
        if (linkTitle && linkTitle === titleKey) {
          try {
            const p = normalizeThreadPath(
              new URL(link.getAttribute('href') || '', window.location.href).pathname
            );
            if (THREAD_PATH_RE.test(p)) return p;
          } catch {}
        }
      }
    }

    return '';
  }

  function findMessengerSidebarRow(threadId, title) {
    if (document.readyState === 'loading') return null;
    const links = queryMessengerThreadLinks();
    const limit = Math.min(links.length, 30);
    const normId = threadId ? normalizeThreadPath(threadId) : '';
    const titleKey = normalizeMessengerTitleKey(title);

    if (normId) {
      for (let i = 0; i < limit; i += 1) {
        const link = links[i];
        try {
          const p = normalizeThreadPath(
            new URL(link.getAttribute('href') || '', window.location.href).pathname
          );
          if (p === normId) {
            const rowEl = link.closest('[role="row"]') || link;
            return { rowEl, link, threadPath: p };
          }
        } catch {}
      }
    }

    if (titleKey) {
      let suffixMatch = null;
      for (let i = 0; i < limit; i += 1) {
        const link = links[i];
        const linkTitle = normalizeMessengerTitleKey(readQuickLinkTitle(link));
        if (!linkTitle) continue;
        try {
          const p = normalizeThreadPath(
            new URL(link.getAttribute('href') || '', window.location.href).pathname
          );
          if (!THREAD_PATH_RE.test(p)) continue;
          if (linkTitle === titleKey) {
            const rowEl = link.closest('[role="row"]') || link;
            return { rowEl, link, threadPath: p };
          }
          if (
            !suffixMatch &&
            linkTitle.length >= 2 &&
            (titleKey.endsWith(` trong ${linkTitle}`) ||
              titleKey.endsWith(` in ${linkTitle}`) ||
              titleKey.endsWith(`: ${linkTitle}`))
          ) {
            const rowEl = link.closest('[role="row"]') || link;
            suffixMatch = { rowEl, link, threadPath: p };
          }
        } catch {}
      }
      if (suffixMatch) return suffixMatch;
    }

    return null;
  }

  function dispatchMessengerWebNotification(title, options) {
    const cleanTitle = title === undefined || title === null ? '' : String(title);
    const opts = options && typeof options === 'object' ? options : {};
    if (opts.silent) return;

    const cleanBody = opts.body === undefined || opts.body === null ? '' : String(opts.body);
    const cleanTag = opts.tag === undefined || opts.tag === null ? '' : String(opts.tag);
    const activeMeta = getActiveMessengerThreadMeta();
    let resolvedThreadId = resolveMessengerThreadIdFromNotification(cleanTitle, opts);

    // Suppress notifications for muted chats/groups (except active incoming calls).
    const sidebarMatch = findMessengerSidebarRow(resolvedThreadId, cleanTitle);
    if (sidebarMatch) {
      if (!resolvedThreadId && sidebarMatch.threadPath) {
        resolvedThreadId = sidebarMatch.threadPath;
      }
      const isCall = MSG_CALL_NOTIFY_RE.test(`${cleanTitle} ${cleanBody}`);
      if (!isCall && isMessengerRowMuted(sidebarMatch.rowEl, null, sidebarMatch.link)) {
        return;
      }
    }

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

  function installMessengerNotificationShim() {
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

        dispatchMessengerWebNotification(this.title, opts);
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
          dispatchMessengerWebNotification(title, options);
          return Promise.resolve();
        };
      }
    } catch {}
  }

  installMessengerNotificationShim();

  // Document-start media pipeline optimization:
  // 1) Force async off-main-thread bitmap decoding on every <img> before src assignment.
  // 2) Default <video> to preload="metadata" and auto-pause off-screen videos/GIFs via
  //    IntersectionObserver (never touching active WebRTC srcObject call streams).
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

  function isChatPath(pathname) {
    return CHAT_PATH_RE.test(pathname || '');
  }

  function isAllowedFacebookTarget(rawHref) {
    try {
      const parsed = new URL(rawHref, window.location.href);
      if (!isTrustedMetaHost(parsed.hostname)) return true;
      if (isMetaAuthHost(parsed.hostname)) return true;
      return ALLOWED_PATH_RE.test(parsed.pathname);
    } catch {
      return false;
    }
  }

  function isAllowedInPageUrl(rawUrl) {
    try {
      const parsed = new URL(rawUrl, window.location.href);
      if (!isTrustedMetaHost(parsed.hostname)) return false;
      if (isMetaAuthHost(parsed.hostname)) return true;
      return ALLOWED_PATH_RE.test(parsed.pathname);
    } catch {
      return false;
    }
  }

  let lastAllowedChatUrl = isChatPath(window.location.pathname)
    ? window.location.href
    : MESSENGER_URL;

  function setImportantIfChanged(el, prop, value) {
    if (!el || !el.style) return;
    if (
      el.style.getPropertyValue(prop) === value &&
      el.style.getPropertyPriority(prop) === 'important'
    ) {
      return;
    }
    el.style.setProperty(prop, value, 'important');
  }

  const LOCK_STYLE_ID = 'messenger-mac-lock-style';

  // Only hide Facebook's top navigation banner on chat pages (/messages, /t, /e2ee).
  // Never inject on /login, /checkpoint, /two_step_verification, or /auth_platform where
  // div[role="banner"] holds login QR codes and Meta auth UI.
  function syncLockStyle() {
    const existing = document.getElementById(LOCK_STYLE_ID);
    if (!isChatPath(window.location.pathname)) {
      if (existing) {
        existing.remove();
      }
      return;
    }
    if (existing) return;
    const target = document.head || document.documentElement;
    if (!target) return;

    const style = document.createElement('style');
    style.id = LOCK_STYLE_ID;
    style.textContent = `
      :root,
      html,
      body,
      .__fb-dark-mode,
      .__fb-light-mode,
      [id^="mount_0_0"],
      [id^="mount_0_0"] > div {
        --header-height: 0px !important;
      }

      div[role="banner"][data-chathub-fb-top-banner="1"]:not([data-chathub-keep-banner="1"]),
      div[role="banner"]:has(
        a[href="/"],
        a[href^="/watch"],
        a[href^="/reel"],
        a[href^="/marketplace"],
        a[href^="/groups"],
        a[href^="/gaming"],
        a[aria-label="Facebook"]
      ):not([data-chathub-keep-banner="1"]):not([role="main"] div[role="banner"]):not([role="navigation"] div[role="banner"]):not([role="dialog"] div[role="banner"]) {
        display: none !important;
        height: 0 !important;
        min-height: 0 !important;
        max-height: 0 !important;
        overflow: hidden !important;
        visibility: hidden !important;
        pointer-events: none !important;
      }

      div[role="banner"] a[href="/"],
      div[role="banner"] a[href^="/watch"],
      div[role="banner"] a[href^="/reel"],
      div[role="banner"] a[href^="/marketplace"],
      div[role="banner"] a[href^="/groups"],
      div[role="banner"] a[href^="/gaming"],
      nav a[href="/"],
      nav a[href^="/watch"],
      nav a[href^="/reel"],
      nav a[href^="/marketplace"],
      nav a[href^="/groups"],
      nav a[href^="/gaming"] {
        display: none !important;
        pointer-events: none !important;
      }

      /* Lock root document overflow so no redundant outer window scrollbar appears on the
         right edge, and collapse inner scrollbar gutters to 0px via standard scrollbar-width: none
         (without legacy ::-webkit-scrollbar). This eliminates both Messenger's purple-to-blue
         bubble-gradient gutter bleed on macOS classic/mouse scrollbar mode and WebKit's O(2^N)
         RenderFlexibleBox relayout bug, while preserving full trackpad/wheel/keyboard scrolling. */
      html,
      body {
        overflow: hidden !important;
      }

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

      #chathub-close-info-btn {
        position: absolute !important;
        top: 12px !important;
        right: 12px !important;
        z-index: 50 !important;
        width: 28px !important;
        height: 28px !important;
        padding: 0 !important;
        border: none !important;
        border-radius: 999px !important;
        display: inline-flex !important;
        align-items: center !important;
        justify-content: center !important;
        background: rgba(0, 0, 0, 0.05) !important;
        color: #5f6368 !important;
        cursor: pointer !important;
        transition: background-color 0.14s ease, color 0.14s ease !important;
      }

      #chathub-close-info-btn:hover {
        background: rgba(0, 0, 0, 0.11) !important;
        color: #1c1e21 !important;
      }

      #chathub-close-info-btn:focus-visible {
        outline: 2px solid #0068ff !important;
        outline-offset: 2px !important;
      }

      .__fb-dark-mode #chathub-close-info-btn {
        background: rgba(255, 255, 255, 0.08) !important;
        color: #b0b3b8 !important;
      }

      .__fb-dark-mode #chathub-close-info-btn:hover {
        background: rgba(255, 255, 255, 0.16) !important;
        color: #f2f3f5 !important;
      }

      /* Lightweight style containment on message rows — avoids layout/size containment so
         we never create per-row stacking contexts (hover menus / reaction pickers stay unclipped)
         and never distort virtualized scroll heights. */
      div[role="grid"] div[role="row"] {
        contain: style;
      }

      /* Crisp native macOS 1px hairline dividers between edge-to-edge Messenger panes */
      .chathub-pane-divider {
        border-left: 1px solid rgba(0, 0, 0, 0.08) !important;
      }

      .__fb-dark-mode .chathub-pane-divider {
        border-left: 1px solid rgba(255, 255, 255, 0.09) !important;
      }

      @media (prefers-color-scheme: dark) {
        :root:not(.__fb-light-mode) .chathub-pane-divider {
          border-left: 1px solid rgba(255, 255, 255, 0.09) !important;
        }
      }
    `;
    target.appendChild(style);
  }

  function near(val, target, tol) {
    return Number.isFinite(val) && Math.abs(val - target) <= tol;
  }

  function shouldSkipSubtree(el) {
    if (!el || el.nodeType !== 1) return true;
    if (el.id === 'messenger-mac-logout-host') return true;
    const role = el.getAttribute('role');
    if (role === 'banner' || role === 'grid' || role === 'row' || role === 'listbox') return true;
    const tag = el.tagName ? el.tagName.toUpperCase() : '';
    if (tag === 'FORM' || tag === 'SVG' || tag === 'TABLE') return true;
    return false;
  }

  function collectShallowBfs(root, maxDepth, seen, out) {
    if (!root || shouldSkipSubtree(root)) return;
    const queue = [{ el: root, depth: 0 }];
    let head = 0;

    while (head < queue.length) {
      const { el, depth } = queue[head];
      head += 1;
      if (!el || shouldSkipSubtree(el)) continue;

      if (!seen.has(el)) {
        seen.add(el);
        out.push(el);
      }

      if (depth >= maxDepth) continue;
      for (const child of el.children) {
        if (!shouldSkipSubtree(child)) {
          queue.push({ el: child, depth: depth + 1 });
        }
      }
    }
  }

  function queueStyleOp(ops, el, prop, value) {
    ops.push([el, prop, value]);
  }

  function flushStyleOps(ops) {
    for (let i = 0; i < ops.length; i += 1) {
      const op = ops[i];
      setImportantIfChanged(op[0], op[1], op[2]);
    }
  }

  const STRIP_CARD_SIDES = [
    ['paddingTop', 'padding-top'],
    ['paddingRight', 'padding-right'],
    ['paddingBottom', 'padding-bottom'],
    ['paddingLeft', 'padding-left'],
    ['gap', 'gap'],
    ['columnGap', 'column-gap'],
    ['rowGap', 'row-gap'],
  ];

  const heightManagedPaneEls = new Set();
  let lastAppliedKeptBannerOffset = 0;
  let keptBannerResizeObserver = null;
  const observedKeptBanners = new Set();

  function queueManagedHeightOps(ops, el, heightExpr, trackPane) {
    if (!el) return;
    queueStyleOp(ops, el, 'height', heightExpr);
    queueStyleOp(ops, el, 'min-height', heightExpr);
    queueStyleOp(ops, el, 'max-height', heightExpr);
    if (trackPane) {
      heightManagedPaneEls.add(el);
    }
  }

  // Read-only collector: gathers style mutations without dirtying layout inside read loops.
  function collectStripOuterCardBoxOps(el, heightExpr, ops) {
    const cs = window.getComputedStyle(el);
    for (let i = 0; i < STRIP_CARD_SIDES.length; i += 1) {
      const [prop, cssName] = STRIP_CARD_SIDES[i];
      const val = parseFloat(cs[prop]) || 0;
      if (val >= 4 && val <= 28) {
        queueStyleOp(ops, el, cssName, '0px');
      }
    }

    const h = heightExpr || '100vh';
    queueStyleOp(ops, el, 'margin', '0px');
    queueStyleOp(ops, el, 'border-radius', '0px');
    queueStyleOp(ops, el, 'border', 'none');
    queueStyleOp(ops, el, 'box-shadow', 'none');
    queueManagedHeightOps(ops, el, h, true);
  }

  let patchedMainEl = null;
  let patchedSidebarEl = null;
  let patchedViewportKey = '';
  let lastSentSidebarWidth = -1;
  let lastSentSidebarCollapsed = null;

  function reportMessengerSidebarWidth(mainEl, force) {
    if (!mainEl || !mainEl.isConnected || !isChatPath(window.location.pathname)) return;
    const left = Math.round(mainEl.getBoundingClientRect().left);
    if (left < 0 || left > 520) return;
    const collapsed = left < 220;
    const widthToSend = collapsed ? 0 : left;
    if (!force && widthToSend === lastSentSidebarWidth && collapsed === lastSentSidebarCollapsed) {
      return;
    }
    lastSentSidebarWidth = widthToSend;
    lastSentSidebarCollapsed = collapsed;
    sendIpc({ action: 'sidebar_width', width: widthToSend, collapsed });
  }

  const E2EE_OR_STATUS_BANNER_RE =
    /mã\s*pin|bộ\s*nhớ\s*an\s*toàn|khôi\s*phục|mã\s*hóa\s*đầu\s*cuối|secure\s*storage|restore\s+chat|enter\s+pin|kết\s*nối\s*lại|mất\s*kết\s*nối/i;

  const FB_TOP_BANNER_LINK_SELECTOR =
    'a[href="/"], a[href^="/watch"], a[href^="/reel"], a[href^="/marketplace"], a[href^="/groups"], a[href^="/gaming"], a[aria-label="Facebook"]';

  const KEPT_BANNER_HIDE_PROPS = [
    'display',
    'height',
    'min-height',
    'max-height',
    'overflow',
    'visibility',
    'pointer-events',
  ];

  function isFacebookTopBanner(banner) {
    if (!banner || banner.nodeType !== 1) return false;
    if (banner.closest('[role="main"], [role="navigation"], [role="dialog"]')) {
      return false;
    }
    const txt = (banner.textContent || '').trim();
    if (txt && E2EE_OR_STATUS_BANNER_RE.test(txt)) {
      return false;
    }
    if (banner.querySelector(FB_TOP_BANNER_LINK_SELECTOR)) {
      return true;
    }
    if (banner.getAttribute('data-chathub-fb-top-banner') === '1' && txt.length > 0) {
      return true;
    }
    const rect = banner.getBoundingClientRect();
    if (rect.top <= 4 && rect.height >= 48 && rect.height <= 64 && txt.length > 0) {
      return true;
    }
    return false;
  }

  function getKeptTopBannerOffset() {
    let maxOffset = 0;
    const banners = document.querySelectorAll('div[role="banner"]');
    for (let i = 0; i < banners.length; i += 1) {
      const b = banners[i];
      if (isFacebookTopBanner(b)) continue;
      if (b.closest('[role="main"], [role="navigation"], [role="dialog"]')) continue;
      const rect = b.getBoundingClientRect();
      if (rect.top <= 16 && rect.height > 1 && rect.height <= 160) {
        const offset = Math.min(160, Math.max(Math.round(rect.height), Math.round(rect.bottom)));
        if (offset > maxOffset) maxOffset = offset;
      }
    }
    return maxOffset;
  }

  function syncKeptBannerObserver(keptTopBanners) {
    if (typeof ResizeObserver !== 'function') return;
    const nextSet = new Set(keptTopBanners);
    for (const el of Array.from(observedKeptBanners)) {
      if (!el.isConnected || !nextSet.has(el)) {
        if (keptBannerResizeObserver) {
          try {
            keptBannerResizeObserver.unobserve(el);
          } catch {}
        }
        observedKeptBanners.delete(el);
      }
    }
    if (nextSet.size === 0) return;
    if (!keptBannerResizeObserver) {
      keptBannerResizeObserver = new ResizeObserver(() => {
        if (
          isChatPath(window.location.pathname) &&
          getKeptTopBannerOffset() !== lastAppliedKeptBannerOffset
        ) {
          scheduleSync(false, 50);
        }
      });
    }
    for (const el of nextSet) {
      if (!observedKeptBanners.has(el)) {
        keptBannerResizeObserver.observe(el);
        observedKeptBanners.add(el);
      }
    }
  }

  function isLayoutHealthy() {
    if (!isChatPath(window.location.pathname)) return true;
    if (!patchedMainEl || !patchedMainEl.isConnected) return false;

    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const viewportKey = `${vw}x${vh}`;
    if (patchedViewportKey !== viewportKey) return false;

    const banners = document.querySelectorAll('div[role="banner"]');
    for (const banner of banners) {
      if (isFacebookTopBanner(banner)) {
        if (banner.getBoundingClientRect().height > 1) {
          return false;
        }
      } else if (
        !banner.closest('[role="main"], [role="navigation"], [role="dialog"]') &&
        banner.getAttribute('data-chathub-fb-top-banner') === '1'
      ) {
        return false;
      }
    }

    const topOffset = getKeptTopBannerOffset();
    if (topOffset !== lastAppliedKeptBannerOffset) return false;
    const expectedH = Math.max(180, vh - topOffset);

    const mainRect = patchedMainEl.getBoundingClientRect();
    if (mainRect.width <= 0 || mainRect.top > topOffset + 2) return false;

    if (Math.abs(mainRect.height - expectedH) > 3) return false;

    const isSplit = mainRect.left >= 180;
    if (isSplit) {
      if (patchedSidebarEl && patchedSidebarEl.isConnected) {
        const sRect = patchedSidebarEl.getBoundingClientRect();
        if (Math.abs(sRect.height - expectedH) > 3) return false;
      } else {
        return false;
      }
    }

    return true;
  }

  function hideBannerAndReclaimLayout(force) {
    syncLockStyle();
    if (!isChatPath(window.location.pathname)) {
      patchedMainEl = null;
      patchedSidebarEl = null;
      cachedFlattenedCardEl = null;
      heightManagedPaneEls.clear();
      lastAppliedKeptBannerOffset = 0;
      syncKeptBannerObserver([]);
      syncStructuralObservers();
      return;
    }

    if (!force && isLayoutHealthy()) {
      return;
    }

    // Write phase 0: collapse Facebook top navbar & explicitly preserve non-FB banners.
    setImportantIfChanged(document.documentElement, '--header-height', '0px');
    if (document.body) {
      setImportantIfChanged(document.body, '--header-height', '0px');
    }

    const banners = document.querySelectorAll('div[role="banner"]');
    const keptTopBanners = [];
    for (const banner of banners) {
      if (!isFacebookTopBanner(banner)) {
        banner.removeAttribute('data-chathub-fb-top-banner');
        if (banner.getAttribute('data-chathub-keep-banner') !== '1') {
          banner.setAttribute('data-chathub-keep-banner', '1');
        }
        for (let i = 0; i < KEPT_BANNER_HIDE_PROPS.length; i += 1) {
          banner.style.removeProperty(KEPT_BANNER_HIDE_PROPS[i]);
        }
        if (!banner.closest('[role="main"], [role="navigation"], [role="dialog"]')) {
          keptTopBanners.push(banner);
        }
        continue;
      }
      banner.removeAttribute('data-chathub-keep-banner');
      if (banner.getAttribute('data-chathub-fb-top-banner') !== '1') {
        banner.setAttribute('data-chathub-fb-top-banner', '1');
      }
      setImportantIfChanged(banner, 'display', 'none');
      setImportantIfChanged(banner, 'height', '0px');
      setImportantIfChanged(banner, 'min-height', '0px');
      setImportantIfChanged(banner, 'max-height', '0px');
      setImportantIfChanged(banner, 'overflow', 'hidden');
      setImportantIfChanged(banner, 'visibility', 'hidden');
      setImportantIfChanged(banner, 'pointer-events', 'none');
    }
    syncKeptBannerObserver(keptTopBanners);

    if (!document.body) return;

    for (const managedEl of Array.from(heightManagedPaneEls)) {
      if (!managedEl || !managedEl.isConnected) {
        heightManagedPaneEls.delete(managedEl);
      }
    }

    const prevKeptBannerOffset = lastAppliedKeptBannerOffset;
    const keptBannerOffset = getKeptTopBannerOffset();
    const paneHeightExpr =
      keptBannerOffset > 0 ? `calc(100vh - ${keptBannerOffset}px)` : '100vh';
    const bannerOffsetChanged = keptBannerOffset !== prevKeptBannerOffset;

    const seen = new Set();
    const skeleton = [];
    const mainAncestorsSet = new Set();

    const mainEl = document.querySelector('div[role="main"]');
    if (mainEl) {
      const chain = [];
      let cur = mainEl;
      while (cur && cur !== document.documentElement) {
        chain.push(cur);
        mainAncestorsSet.add(cur);
        if (cur === document.body) break;
        cur = cur.parentElement;
      }
      chain.reverse();
      for (const node of chain) {
        if (!seen.has(node) && !shouldSkipSubtree(node)) {
          seen.add(node);
          skeleton.push(node);
        }
      }
    }

    const mountRoots = document.querySelectorAll('[id^="mount_0_0"]');
    for (const mountRoot of mountRoots) {
      collectShallowBfs(mountRoot, 6, seen, skeleton);
    }

    if (mainEl) {
      collectShallowBfs(mainEl, 6, seen, skeleton);
    }

    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const expectedPaneH = Math.max(180, vh - keptBannerOffset);

    // FastDOM Read Phase 1A: read computed styles & rects for all skeleton nodes with ZERO writes.
    const topOps = [];
    const skeletonSnapshots = [];
    let anyTopOffsetChanged = false;

    for (let i = 0; i < skeleton.length; i += 1) {
      const el = skeleton[i];
      const cs = window.getComputedStyle(el);
      const headerVar = cs.getPropertyValue('--header-height').trim();
      if (headerVar && headerVar !== '0px') {
        queueStyleOp(topOps, el, '--header-height', '0px');
      }

      const rect = el.getBoundingClientRect();
      if (rect.width <= 0 && rect.height <= 0) continue;
      skeletonSnapshots.push({ el, cs, rect });

      const isTopLevel =
        rect.width >= vw - 20 ||
        mainAncestorsSet.has(el) ||
        el.getAttribute('role') === 'main';

      if (isTopLevel) {
        const padTop = parseFloat(cs.paddingTop) || 0;
        const marginTop = parseFloat(cs.marginTop) || 0;
        const topVal = parseFloat(cs.top) || 0;

        if (
          rect.top >= keptBannerOffset + 50 &&
          rect.top <= keptBannerOffset + 62 &&
          topVal >= 50 &&
          topVal <= 62
        ) {
          queueStyleOp(topOps, el, 'top', '0px');
          anyTopOffsetChanged = true;
        }
        if (padTop >= 50 && padTop <= 62) {
          queueStyleOp(topOps, el, 'padding-top', '0px');
          anyTopOffsetChanged = true;
        }
        if (marginTop >= 50 && marginTop <= 62) {
          queueStyleOp(topOps, el, 'margin-top', '0px');
          anyTopOffsetChanged = true;
        }
      }
    }

    // Write Phase 1A
    flushStyleOps(topOps);

    // FastDOM Read Phase 1B: reuse snapshots if no top offsets changed; otherwise 1 fresh layout pass.
    const heightOps = [];
    for (let i = 0; i < skeletonSnapshots.length; i += 1) {
      const snap = skeletonSnapshots[i];
      const el = snap.el;
      const rect = anyTopOffsetChanged ? el.getBoundingClientRect() : snap.rect;
      const cs = anyTopOffsetChanged ? window.getComputedStyle(el) : snap.cs;

      const T = Math.max(0, Math.round(rect.top));
      const bottomGap = vh - rect.bottom;
      const hPx = parseFloat(cs.height);
      const minHPx = parseFloat(cs.minHeight);
      const maxHPx = parseFloat(cs.maxHeight);

      if (T <= keptBannerOffset + 2) {
        const isRootAboveKeptBanner = keptBannerOffset > 0 && T <= 2;
        const baseTargetH = isRootAboveKeptBanner ? vh : expectedPaneH;
        const targetExpr = isRootAboveKeptBanner ? '100vh' : paneHeightExpr;
        const trackAsPane =
          !isRootAboveKeptBanner &&
          (T > 2 || (mainEl && (el === mainEl || mainEl.contains(el))));
        const shortByBanner =
          rect.height >= baseTargetH - 120 && bottomGap >= 48 && bottomGap <= 64;
        const hClamped = near(hPx, baseTargetH - 56, 6);
        const minClamped = near(minHPx, baseTargetH - 56, 6);
        const maxClamped = near(maxHPx, baseTargetH - 56, 6);

        if (shortByBanner || hClamped || minClamped) {
          queueManagedHeightOps(heightOps, el, targetExpr, trackAsPane);
        } else if (maxClamped) {
          queueStyleOp(heightOps, el, 'max-height', targetExpr);
        }
      } else if (keptBannerOffset === 0 && T > 2 && T <= 32) {
        const expectedGap = T + 56;
        const expectedH = vh - 56 - T * 2;
        const targetExpr = `calc(100vh - ${T * 2}px)`;
        const shortByBanner = rect.height >= vh - 140 && Math.abs(bottomGap - expectedGap) <= 8;
        const hClamped = near(hPx, expectedH, 6);
        const minClamped = near(minHPx, expectedH, 6);
        const maxClamped = near(maxHPx, expectedH, 6);

        if (shortByBanner) {
          queueStyleOp(heightOps, el, 'height', targetExpr);
          queueStyleOp(heightOps, el, 'min-height', targetExpr);
          queueStyleOp(heightOps, el, 'max-height', targetExpr);
        } else if (hClamped || minClamped || maxClamped) {
          if (hClamped) queueStyleOp(heightOps, el, 'height', targetExpr);
          if (minClamped) queueStyleOp(heightOps, el, 'min-height', targetExpr);
          if (maxClamped) queueStyleOp(heightOps, el, 'max-height', targetExpr);
        }
      }
    }

    // Write Phase 1B
    flushStyleOps(heightOps);

    if (mainEl) {
      // FastDOM Read Phase 2: measure split container, pruned main wrappers, and sidebar BEFORE mutating.
      const initialMainRect = mainEl.getBoundingClientRect();
      if (initialMainRect.width < 260 || initialMainRect.height < 180) {
        return;
      }
      const paneOps = [];
      let rightPaneRoot = mainEl;
      let rightPaneLeft = initialMainRect.left;
      let splitContainer = mainEl.parentElement;

      while (
        splitContainer &&
        splitContainer !== document.body &&
        splitContainer !== document.documentElement
      ) {
        const ancRect = splitContainer.getBoundingClientRect();
        const wrapsOnlyRightPane =
          ancRect.left >= initialMainRect.left - 32 &&
          ancRect.width <= initialMainRect.width + 64;
        if (wrapsOnlyRightPane) {
          collectStripOuterCardBoxOps(splitContainer, paneHeightExpr, paneOps);
          rightPaneRoot = splitContainer;
          rightPaneLeft = Math.min(rightPaneLeft, ancRect.left);
          splitContainer = splitContainer.parentElement;
        } else {
          break;
        }
      }

      if (
        splitContainer &&
        splitContainer !== document.body &&
        splitContainer !== document.documentElement
      ) {
        const pCs = window.getComputedStyle(splitContainer);
        const pt = parseFloat(pCs.paddingTop) || 0;
        const pr = parseFloat(pCs.paddingRight) || 0;
        const pb = parseFloat(pCs.paddingBottom) || 0;
        const pl = parseFloat(pCs.paddingLeft) || 0;
        const gapVal = parseFloat(pCs.gap) || 0;
        const colGapVal = parseFloat(pCs.columnGap) || 0;

        if (pt >= 4 && pt <= 28) queueStyleOp(paneOps, splitContainer, 'padding-top', '0px');
        if (pr >= 4 && pr <= 28) queueStyleOp(paneOps, splitContainer, 'padding-right', '0px');
        if (pb >= 4 && pb <= 28) queueStyleOp(paneOps, splitContainer, 'padding-bottom', '0px');
        if (pl >= 4 && pl <= 28) queueStyleOp(paneOps, splitContainer, 'padding-left', '0px');
        if (gapVal >= 4 && gapVal <= 28) queueStyleOp(paneOps, splitContainer, 'gap', '0px');
        if (colGapVal >= 4 && colGapVal <= 28) {
          queueStyleOp(paneOps, splitContainer, 'column-gap', '0px');
        }
      }

      collectStripOuterCardBoxOps(mainEl, paneHeightExpr, paneOps);

      // Pruned BFS inside mainEl: never descend into small subtrees (messages/headers/buttons),
      // avoiding exponential WebKit flexbox layout thrashing.
      const minWrapperWidth = initialMainRect.width * 0.55;
      const minWrapperHeight = vh * 0.55;
      const descSeen = new Set([mainEl]);
      const descQueue = [];
      for (const child of mainEl.children) {
        if (!shouldSkipSubtree(child)) {
          descQueue.push({ el: child, depth: 1 });
        }
      }

      let dHead = 0;
      let descVisited = 0;
      const maxDescVisited = 200;
      while (dHead < descQueue.length && descVisited < maxDescVisited) {
        const { el: desc, depth } = descQueue[dHead];
        dHead += 1;
        if (!desc || descSeen.has(desc) || shouldSkipSubtree(desc)) continue;
        descSeen.add(desc);
        descVisited += 1;

        const dRect = desc.getBoundingClientRect();
        const isZeroBox = dRect.width === 0 && dRect.height === 0;
        if (!isZeroBox && (dRect.width < minWrapperWidth || dRect.height < minWrapperHeight)) {
          continue;
        }

        if (
          heightManagedPaneEls.has(desc) ||
          (dRect.width >= minWrapperWidth &&
            dRect.top <= keptBannerOffset + 28 &&
            dRect.bottom >= vh - Math.max(88, Math.max(keptBannerOffset, prevKeptBannerOffset) + 32))
        ) {
          collectStripOuterCardBoxOps(desc, paneHeightExpr, paneOps);
        }

        if (depth < 16) {
          for (const child of desc.children) {
            if (!shouldSkipSubtree(child)) {
              descQueue.push({ el: child, depth: depth + 1 });
            }
          }
        }
      }

      patchedSidebarEl = null;

      if (rightPaneLeft >= 180) {
        const leftTargets = new Set();

        if (splitContainer) {
          for (const sibling of splitContainer.children) {
            if (!sibling || sibling === rightPaneRoot || shouldSkipSubtree(sibling)) continue;
            const sRect = sibling.getBoundingClientRect();
            if (sRect.width > 0 && sRect.right <= rightPaneLeft + 8) {
              leftTargets.add(sibling);
            }
          }
        }

        const navEls = document.querySelectorAll('div[role="navigation"]');
        for (const navEl of navEls) {
          const nRect = navEl.getBoundingClientRect();
          if (
            nRect.width > 0 &&
            nRect.right <= rightPaneLeft + 8 &&
            nRect.height >= expectedPaneH - 80
          ) {
            leftTargets.add(navEl);
          }
        }

        let patchedSidebarWidth = 0;
        let fallbackSidebarEl = null;
        for (const leftEl of leftTargets) {
          const leftWidth = leftEl.getBoundingClientRect().width;
          if (leftWidth >= 180 && leftWidth > patchedSidebarWidth) {
            patchedSidebarEl = leftEl;
            patchedSidebarWidth = leftWidth;
          } else if (!fallbackSidebarEl) {
            fallbackSidebarEl = leftEl;
          }
          queueStyleOp(paneOps, leftEl, 'margin', '0px');
          queueStyleOp(paneOps, leftEl, 'border-radius', '0px');
          queueManagedHeightOps(paneOps, leftEl, paneHeightExpr, true);

          const lSeen = new Set([leftEl]);
          const lList = [];
          collectShallowBfs(leftEl, 3, lSeen, lList);
          for (const inner of lList) {
            if (inner === leftEl) continue;
            const iRect = inner.getBoundingClientRect();
            const isTrackedInner = heightManagedPaneEls.has(inner);
            if (
              isTrackedInner ||
              (iRect.width > 0 &&
                iRect.right <= rightPaneLeft + 8 &&
                iRect.height >= expectedPaneH - Math.max(140, prevKeptBannerOffset + 40))
            ) {
              queueStyleOp(paneOps, inner, 'margin', '0px');
              queueStyleOp(paneOps, inner, 'border-radius', '0px');
              if (
                isTrackedInner ||
                iRect.height < expectedPaneH - 2 ||
                iRect.height > expectedPaneH + 2
              ) {
                queueManagedHeightOps(paneOps, inner, paneHeightExpr, true);
              }
            }
          }
        }
        if (!patchedSidebarEl) {
          patchedSidebarEl = fallbackSidebarEl;
        }
      }

      // When keptBannerOffset transitions (0 -> N or N -> 0 for any N in 2..=160px),
      // update every connected managed pane/card element atomically in the same FastDOM batch.
      if (bannerOffsetChanged) {
        for (const managedEl of heightManagedPaneEls) {
          if (managedEl && managedEl.isConnected) {
            queueManagedHeightOps(paneOps, managedEl, paneHeightExpr, true);
          }
        }
      }

      // Write Phase 2: apply all split/main/sidebar style fixes in a single un-interleaved batch.
      flushStyleOps(paneOps);
      lastAppliedKeptBannerOffset = keptBannerOffset;

      if (rightPaneLeft >= 180) {
        mainEl.classList.add('chathub-pane-divider');
      } else {
        mainEl.classList.remove('chathub-pane-divider');
      }

      patchedMainEl = mainEl;
      patchedViewportKey = `${vw}x${vh}`;
      syncStructuralObservers();
      flattenChatPaneCards(true);
    }
  }

  // FastDOM edge-to-edge card flattener: removes Messenger's floating rounded-card gray
  // margins/padding/border-radius/shadow on both the active chat pane and right info panel
  // after lazy React hydration or chat-to-chat SPA switches (<0.5ms, skips message grid).
  const PANE_EDGE_PROPS = [
    ['paddingTop', 'padding-top'],
    ['paddingRight', 'padding-right'],
    ['paddingBottom', 'padding-bottom'],
    ['paddingLeft', 'padding-left'],
    ['marginTop', 'margin-top'],
    ['marginRight', 'margin-right'],
    ['marginBottom', 'margin-bottom'],
    ['marginLeft', 'margin-left'],
    ['gap', 'gap'],
    ['columnGap', 'column-gap'],
    ['rowGap', 'row-gap'],
  ];

  function collectInsetAndSpacingStripOps(el, cs, ops) {
    for (let i = 0; i < PANE_EDGE_PROPS.length; i += 1) {
      const [prop, cssName] = PANE_EDGE_PROPS[i];
      const val = parseFloat(cs[prop]) || 0;
      if (val >= 4 && val <= 32) {
        queueStyleOp(ops, el, cssName, '0px');
      }
    }
    if (cs.position === 'absolute') {
      const insetProps = [
        ['top', 'top'],
        ['right', 'right'],
        ['bottom', 'bottom'],
        ['left', 'left'],
      ];
      for (let i = 0; i < insetProps.length; i += 1) {
        const [prop, cssName] = insetProps[i];
        const val = parseFloat(cs[prop]) || 0;
        if (val >= 4 && val <= 32) {
          queueStyleOp(ops, el, cssName, '0px');
        }
      }
    }
  }

  function hasNonZeroBorderRadius(cs) {
    return (
      (parseFloat(cs.borderTopLeftRadius) || 0) >= 4 ||
      (parseFloat(cs.borderTopRightRadius) || 0) >= 4 ||
      (parseFloat(cs.borderBottomLeftRadius) || 0) >= 4 ||
      (parseFloat(cs.borderBottomRightRadius) || 0) >= 4
    );
  }

  let cachedFlattenedCardEl = null;
  let cachedFlattenedViewportKey = '';

  function flattenChatPaneCards(forceScan) {
    if (!isChatPath(window.location.pathname)) {
      cachedFlattenedCardEl = null;
      return false;
    }
    const mainEl =
      (patchedMainEl && patchedMainEl.isConnected && patchedMainEl) ||
      document.querySelector('div[role="main"]');
    if (!mainEl) return false;

    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const topOffset = getKeptTopBannerOffset();
    const expectedH = Math.max(180, vh - topOffset);
    const paneHeightExpr = topOffset > 0 ? `calc(100vh - ${topOffset}px)` : '100vh';
    const viewportKey = `${vw}x${vh}@${topOffset}`;

    // O(1) steady-state fast path: skip BFS when the active chat card is already flattened.
    if (
      !forceScan &&
      cachedFlattenedCardEl &&
      cachedFlattenedCardEl.isConnected &&
      cachedFlattenedViewportKey === viewportKey &&
      (cachedFlattenedCardEl.style.getPropertyValue('border-radius') === '0px' ||
        cachedFlattenedCardEl.style.getPropertyValue('box-shadow') === 'none')
    ) {
      const cr = cachedFlattenedCardEl.getBoundingClientRect();
      if (cr.top <= topOffset + 2 && cr.bottom >= vh - 2 && cr.width >= 220) {
        reportMessengerSidebarWidth(mainEl);
        return true;
      }
    }

    const minCardWidth = 220;

    // FastDOM Read Phase: inspect only full-height outer pane wrappers above the message grid.
    // Strict invariant: `rect.top <= topOffset + 28 && rect.bottom >= vh - 36` guarantees we ONLY touch
    // outer floating cards & their backdrop wrappers, NEVER the inner message scroller (top >= 52,
    // bottom <= vh - 52) or header/composer bars.
    const ops = [];
    const seen = new Set();
    const queue = [{ el: mainEl, depth: 0 }];
    let head = 0;
    let visited = 0;
    const maxVisited = 96;
    let foundFloatingCard = false;
    let primaryCardEl = null;

    while (head < queue.length && visited < maxVisited) {
      const { el, depth } = queue[head];
      head += 1;
      if (!el || seen.has(el)) continue;
      if (el !== mainEl && shouldSkipSubtree(el)) continue;
      const role = el.getAttribute('role');
      if (role === 'navigation' || role === 'textbox' || el.getAttribute('contenteditable') === 'true') {
        continue;
      }
      seen.add(el);
      visited += 1;

      const rect = el.getBoundingClientRect();
      const isZeroBox = rect.width === 0 && rect.height === 0;
      const isTrackedCard = heightManagedPaneEls.has(el);
      const minBottom =
        vh - Math.max(36, Math.max(topOffset, lastAppliedKeptBannerOffset) + 32);
      if (
        !isZeroBox &&
        !isTrackedCard &&
        (rect.width < minCardWidth || rect.top > topOffset + 28 || rect.bottom < minBottom)
      ) {
        continue;
      }

      if (!isZeroBox) {
        const cs = window.getComputedStyle(el);
        const rounded = hasNonZeroBorderRadius(cs);
        const shadowed = Boolean(cs.boxShadow && cs.boxShadow !== 'none');
        const hasOuterGap =
          rect.top >= topOffset + 4 ||
          rect.bottom <= vh - 4 ||
          (rect.right >= vw - 36 && rect.right <= vw - 4);

        if (rounded || shadowed || hasOuterGap || isTrackedCard) {
          if (rounded || shadowed) {
            foundFloatingCard = true;
            if (!primaryCardEl && rect.width >= mainEl.offsetWidth * 0.5) {
              primaryCardEl = el;
            }
          }
          // Strip outer margins/insets on the card itself, preserving its internal content padding.
          const marginProps = [
            ['marginTop', 'margin-top'],
            ['marginRight', 'margin-right'],
            ['marginBottom', 'margin-bottom'],
            ['marginLeft', 'margin-left'],
          ];
          for (let i = 0; i < marginProps.length; i += 1) {
            const [prop, cssName] = marginProps[i];
            const val = parseFloat(cs[prop]) || 0;
            if (val >= 4 && val <= 32) {
              queueStyleOp(ops, el, cssName, '0px');
            }
          }
          if (rounded) {
            queueStyleOp(ops, el, 'border-radius', '0px');
          }
          if (shadowed) {
            queueStyleOp(ops, el, 'box-shadow', 'none');
          }
          if (
            isTrackedCard ||
            rect.height < expectedH - 2 ||
            rect.height > expectedH + 2 ||
            rect.top >= topOffset + 4 ||
            rect.bottom <= vh - 4
          ) {
            queueManagedHeightOps(ops, el, paneHeightExpr, true);
          }

          // Strip gray backdrop padding/gap on outer wrapper ancestors up to mainEl.parentElement.
          let anc = el.parentElement;
          let steps = 0;
          while (
            anc &&
            anc !== document.body &&
            anc !== document.documentElement &&
            steps < 12
          ) {
            const ancCs = window.getComputedStyle(anc);
            collectInsetAndSpacingStripOps(anc, ancCs, ops);
            if (hasNonZeroBorderRadius(ancCs)) {
              queueStyleOp(ops, anc, 'border-radius', '0px');
            }
            if (ancCs.boxShadow && ancCs.boxShadow !== 'none') {
              queueStyleOp(ops, anc, 'box-shadow', 'none');
            }
            if (anc === mainEl.parentElement) break;
            anc = anc.parentElement;
            steps += 1;
          }
        }
      }

      if (depth < 14) {
        const children = el.children;
        for (let i = 0; i < children.length; i += 1) {
          const child = children[i];
          if (!shouldSkipSubtree(child)) {
            queue.push({ el: child, depth: depth + 1 });
          }
        }
      }
    }

    // FastDOM Write Phase: flush all card-flattening styles in one pass.
    if (ops.length > 0) {
      flushStyleOps(ops);
    }
    if (primaryCardEl) {
      cachedFlattenedCardEl = primaryCardEl;
      cachedFlattenedViewportKey = viewportKey;
    }

    const mainRect = mainEl.getBoundingClientRect();
    if (mainRect.left >= 180) {
      mainEl.classList.add('chathub-pane-divider');
    } else {
      mainEl.classList.remove('chathub-pane-divider');
    }
    reportMessengerSidebarWidth(mainEl);

    return foundFloatingCard || ops.length > 0;
  }

  let cardFlattenTimer = null;

  function scheduleCardFlatten(delayMs, followUpDelays, forceScan) {
    if (cardFlattenTimer) {
      clearTimeout(cardFlattenTimer);
    }
    const remaining = Array.isArray(followUpDelays) ? followUpDelays.slice() : [];
    cardFlattenTimer = setTimeout(() => {
      cardFlattenTimer = null;
      const settled = flattenChatPaneCards(Boolean(forceScan));
      // Early-exit: stop follow-up retries as soon as the card is confirmed flat.
      if (!settled && remaining.length > 0) {
        const nextDelay = remaining.shift();
        scheduleCardFlatten(nextDelay, remaining, false);
      }
    }, delayMs);
  }

  // Logout & connection status now live in ChatHub's unified macOS top bar.
  let observedMainEl = null;
  let mainResizeObserver = null;

  let onlineRecheckTimer = null;

  function updateOnlineStatusUi() {
    sendIpc({ action: 'connection_state', online: navigator.onLine !== false });
  }

  window.__chathubScheduleOnlineRecheck = () => {
    if (onlineRecheckTimer) {
      clearTimeout(onlineRecheckTimer);
    }
    onlineRecheckTimer = setTimeout(() => {
      onlineRecheckTimer = null;
      updateOnlineStatusUi();
    }, 4000);
  };

  function attachMainObserver(mainEl) {
    if (typeof ResizeObserver !== 'function') return;
    if (observedMainEl === mainEl) return;

    if (mainResizeObserver) {
      mainResizeObserver.disconnect();
    }
    observedMainEl = mainEl;
    if (!mainEl) return;

    mainResizeObserver = new ResizeObserver(() => {
      reportMessengerSidebarWidth(mainEl);
      scheduleSync(false);
      scheduleInfoPanelSync(100);
    });
    mainResizeObserver.observe(mainEl);
  }

  let cachedInfoPanelEl = null;
  let infoPanelTimer = null;

  const INFO_PANEL_MARKERS = [
    'thông tin về đoạn chat',
    'tùy chỉnh đoạn chat',
    'file phương tiện và file',
    'quyền riêng tư và hỗ trợ',
    'chat info',
    'customize chat',
    'media, files',
    'privacy & support',
  ];

  function matchesInfoPanelGeometry(el, vw, vh) {
    if (!el || !el.isConnected) return false;
    const w = el.offsetWidth;
    if (w < 220 || w > 440) return false;
    const h = el.offsetHeight;
    if (h < vh * 0.55) return false;
    const rect = el.getBoundingClientRect();
    return rect.left < vw - 160 && rect.right >= vw - 36 && rect.top <= 72;
  }

  // Lightweight marker check on buttons/headings only — never calls textContent on full chat DOM.
  function elementHasInfoPanelMarkers(el) {
    const controls = el.querySelectorAll('[role="button"], button, [role="heading"], h2, h3, h4');
    const limit = Math.min(controls.length, 48);
    for (let i = 0; i < limit; i += 1) {
      const node = controls[i];
      if (!node || node.childElementCount > 10) continue;
      const txt = (node.textContent || '').trim().toLowerCase();
      if (!txt || txt.length > 96) continue;
      if (INFO_PANEL_MARKERS.some((m) => txt.includes(m))) {
        return true;
      }
    }
    return false;
  }

  function findMessengerInfoToggleButton() {
    const labelPatterns = [
      'thông tin về cuộc trò chuyện',
      'thông tin về đoạn chat',
      'đóng thông tin',
      'mở thông tin',
      'conversation information',
      'chat information',
      'toggle conversation',
    ];
    const mainEl = (patchedMainEl && patchedMainEl.isConnected && patchedMainEl) || document.querySelector('div[role="main"]');
    if (!mainEl) return null;
    const buttons = mainEl.querySelectorAll('[role="button"], button');
    for (const btn of buttons) {
      if (btn.id === 'chathub-close-info-btn') continue;
      const label = (btn.getAttribute('aria-label') || '').toLowerCase();
      if (!label) continue;
      if (labelPatterns.some((p) => label.includes(p))) {
        const rect = btn.getBoundingClientRect();
        if (rect.width > 0 && rect.height > 0 && rect.top <= 96) {
          return btn;
        }
      }
    }

    // Fallback: rightmost header action button in the active conversation top bar.
    const openPanel = findMessengerInfoPanel();
    const headerMaxRight = openPanel
      ? openPanel.getBoundingClientRect().left + 8
      : window.innerWidth;
    let rightmost = null;
    let maxRight = -1;
    for (const btn of buttons) {
      if (btn.id === 'chathub-close-info-btn') continue;
      const rect = btn.getBoundingClientRect();
      if (
        rect.top >= 0 &&
        rect.top <= 72 &&
        rect.width >= 20 &&
        rect.width <= 48 &&
        rect.height >= 20 &&
        rect.height <= 48 &&
        rect.right > maxRight &&
        rect.right <= headerMaxRight
      ) {
        maxRight = rect.right;
        rightmost = btn;
      }
    }
    return rightmost;
  }

  function toggleMessengerInfoPanel() {
    const btn = findMessengerInfoToggleButton();
    if (!btn) return false;
    try {
      btn.click();
      scheduleInfoPanelSync(120, [320, 650]);
      return true;
    } catch {
      return false;
    }
  }

  window.__chathubToggleInfoPanel = toggleMessengerInfoPanel;

  function findMessengerInfoPanel() {
    if (!isChatPath(window.location.pathname)) {
      cachedInfoPanelEl = null;
      return null;
    }
    const vw = window.innerWidth;
    const vh = window.innerHeight;

    if (cachedInfoPanelEl && matchesInfoPanelGeometry(cachedInfoPanelEl, vw, vh)) {
      return cachedInfoPanelEl;
    }

    const mainEl =
      (patchedMainEl && patchedMainEl.isConnected && patchedMainEl) ||
      document.querySelector('div[role="main"]');
    if (!mainEl) {
      cachedInfoPanelEl = null;
      return null;
    }

    // Fast path 1: Semantic complementary landmark inside main or document.
    const comp =
      mainEl.querySelector('div[role="complementary"]') ||
      document.querySelector('div[role="complementary"]');
    if (comp && matchesInfoPanelGeometry(comp, vw, vh) && elementHasInfoPanelMarkers(comp)) {
      cachedInfoPanelEl = comp;
      return comp;
    }

    // Fast path 2: Shallow BFS over layout wrappers only (skips message grids & forms,
    // never enumerates all <div> elements inside mainEl).
    const queue = [{ el: mainEl, branchDepth: 0, totalDepth: 0 }];
    if (mainEl.parentElement && mainEl.parentElement !== document.body) {
      for (const sib of mainEl.parentElement.children) {
        if (sib !== mainEl && !shouldSkipSubtree(sib)) {
          queue.push({ el: sib, branchDepth: 1, totalDepth: 1 });
        }
      }
    }

    let head = 0;
    let visited = 0;
    const maxVisited = 64;
    let best = null;
    let bestArea = Infinity;

    while (head < queue.length && visited < maxVisited) {
      const { el, branchDepth, totalDepth } = queue[head];
      head += 1;
      if (!el || el.nodeType !== 1) continue;
      if (el !== mainEl && shouldSkipSubtree(el)) continue;
      const role = el.getAttribute('role');
      if (role === 'navigation' || role === 'textbox' || el.getAttribute('contenteditable') === 'true') {
        continue;
      }
      visited += 1;

      if (el !== mainEl && matchesInfoPanelGeometry(el, vw, vh) && elementHasInfoPanelMarkers(el)) {
        const area = el.offsetWidth * el.offsetHeight;
        if (area < bestArea) {
          bestArea = area;
          best = el;
        }
      }

      if (branchDepth >= 4 || totalDepth >= 10) continue;
      const children = el.children;
      const nextBranchDepth = children.length > 1 ? branchDepth + 1 : branchDepth;
      for (let i = 0; i < children.length; i += 1) {
        const child = children[i];
        if (!shouldSkipSubtree(child)) {
          queue.push({ el: child, branchDepth: nextBranchDepth, totalDepth: totalDepth + 1 });
        }
      }
    }

    cachedInfoPanelEl = best;
    return best;
  }

  function syncInfoPanelCloseButton() {
    const existing = document.getElementById('chathub-close-info-btn');
    if (!isChatPath(window.location.pathname)) {
      cachedInfoPanelEl = null;
      if (existing) existing.remove();
      return false;
    }

    // O(1) steady-state check when panel is already cached and button is still attached.
    if (
      cachedInfoPanelEl &&
      existing &&
      existing.parentElement === cachedInfoPanelEl &&
      matchesInfoPanelGeometry(cachedInfoPanelEl, window.innerWidth, window.innerHeight)
    ) {
      return true;
    }

    const panel = findMessengerInfoPanel();
    if (!panel) {
      if (existing) existing.remove();
      return false;
    }

    if (window.getComputedStyle(panel).position === 'static') {
      panel.style.position = 'relative';
    }

    let btn = existing;
    if (!btn) {
      btn = document.createElement('button');
      btn.id = 'chathub-close-info-btn';
      btn.type = 'button';
      btn.title = 'Ẩn thông tin đoạn chat (⌘I)';
      btn.setAttribute('aria-label', 'Ẩn thông tin đoạn chat');
      btn.innerHTML =
        '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><line x1="18" y1="6" x2="6" y2="18"/><line x1="6" y1="6" x2="18" y2="18"/></svg>';
      btn.addEventListener('click', (event) => {
        event.preventDefault();
        event.stopPropagation();
        toggleMessengerInfoPanel();
      });
    }

    if (btn.parentElement !== panel) {
      panel.appendChild(btn);
    }
    panel.classList.add('chathub-pane-divider');
    flattenChatPaneCards(true);
    return true;
  }

  // Bounded follow-up retries handle cold React lazy-load (>140ms) with 0 hot-path cost:
  // stops immediately on the first pass that attaches the close button.
  function scheduleInfoPanelSync(delayMs, followUpDelays) {
    if (infoPanelTimer) {
      clearTimeout(infoPanelTimer);
    }
    const remaining = Array.isArray(followUpDelays) ? followUpDelays.slice() : [];
    infoPanelTimer = setTimeout(() => {
      infoPanelTimer = null;
      const attached = syncInfoPanelCloseButton();
      if (!attached && remaining.length > 0) {
        const nextDelay = remaining.shift();
        scheduleInfoPanelSync(nextDelay, remaining);
      }
    }, delayMs);
  }

  function syncFooter() {
    const existing = document.getElementById('messenger-mac-logout-host');
    if (existing) existing.remove();
    const mainEl =
      (patchedMainEl && patchedMainEl.isConnected && patchedMainEl) ||
      document.querySelector('div[role="main"]');
    attachMainObserver(mainEl);
  }

  function enforceSpaRoute() {
    if (!isAllowedInPageUrl(window.location.href)) {
      window.location.replace(lastAllowedChatUrl || MESSENGER_URL);
      return false;
    }
    if (isChatPath(window.location.pathname)) {
      lastAllowedChatUrl = window.location.href;
    }
    return true;
  }

  const USER_QUIET_WINDOW_MS = 700;
  let lastUserActivityTs = 0;
  let deferredUnreadTimer = null;
  let cachedThreadListRoot = null;
  let observedThreadListRoot = null;
  let threadListObserver = null;
  let lastSentUnreadCount = -1;
  let threadListUnreadDirty = true;
  let lastPriority2UnreadScanTs = 0;
  const UNREAD_PRIORITY2_SAFETY_MS = 16000;

  function markUserActivity() {
    lastUserActivityTs = performance.now();
  }

  window.addEventListener('keydown', markUserActivity, { passive: true, capture: true });
  window.addEventListener('input', markUserActivity, { passive: true, capture: true });
  window.addEventListener('wheel', markUserActivity, { passive: true, capture: true });

  function attachThreadListObserver(rootEl) {
    if (!rootEl || rootEl === document || observedThreadListRoot === rootEl) return;
    if (threadListObserver) {
      threadListObserver.disconnect();
    }
    observedThreadListRoot = rootEl;
    threadListUnreadDirty = true;
    threadListObserver = new MutationObserver(() => {
      threadListUnreadDirty = true;
      scheduleUnreadSync(800);
      scheduleMessengerDomNotifyCheck(400);
      scheduleMessengerArchiveCapture(550);
      if (unifiedModeActive) {
        scheduleUnifiedScrape(220);
      }
    });
    threadListObserver.observe(rootEl, {
      childList: true,
      subtree: true,
      characterData: true,
      attributes: true,
      attributeFilter: ['aria-label', 'aria-current'],
    });
  }

  function ensureMessengerThreadListObserver() {
    if (!isChatPath(window.location.pathname)) return false;
    if (observedThreadListRoot && observedThreadListRoot.isConnected) return true;

    const mainEl =
      (patchedMainEl && patchedMainEl.isConnected && patchedMainEl) ||
      document.querySelector('div[role="main"]');
    const mainLeft = mainEl ? mainEl.getBoundingClientRect().left : 420;
    const isSplit = mainLeft >= 180;
    const links = queryMessengerThreadLinks();
    const limit = Math.min(links.length, 20);
    for (let i = 0; i < limit; i += 1) {
      const link = links[i];
      const rect = link.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) continue;
      if (isSplit && rect.left >= mainLeft) continue;
      const container = link.closest('[role="navigation"]') || link.closest('[role="grid"]');
      if (container && container !== mainEl && (!mainEl || !mainEl.contains(container))) {
        cachedThreadListRoot = container;
        attachThreadListObserver(container);
        return true;
      }
    }

    const navRoot = findWideMessengerNavRoot();
    if (
      navRoot &&
      navRoot !== mainEl &&
      (!mainEl || !mainEl.contains(navRoot)) &&
      navRoot.querySelector(THREAD_LINK_SELECTOR)
    ) {
      cachedThreadListRoot = navRoot;
      attachThreadListObserver(navRoot);
      return true;
    }
    return false;
  }

  let cachedChatsRailEl = null;

  function parseChatsControlBadge(el) {
    const label = (el.getAttribute('aria-label') || '').toLowerCase();
    const isChatsControl =
      label.includes('chats') ||
      label.includes('đoạn chat') ||
      el.getAttribute('href') === '/messages/';
    if (!isChatsControl) return null;

    const rect = el.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0 || rect.left > 88 || rect.width > 96) return null;

    cachedChatsRailEl = el;

    // Case A: Explicit unread number inside aria-label (e.g., "Chats, 3 unread" / "Đoạn chat, 99+ chưa đọc")
    const labelNum = /(\d+)\s*(\+)?\s*(unread|chưa đọc|tin nhắn mới|new message)/i.exec(label);
    if (labelNum) {
      const n = Number(labelNum[1]) || 0;
      return labelNum[2] && n >= 99 ? 100 : n;
    }

    // Case B: Small numeric pill badge inside the Chats rail button
    const spans = el.querySelectorAll('span, div');
    for (const s of spans) {
      if (s.childElementCount > 0) continue;
      const txt = (s.textContent || '').trim();
      if (!/^\d{1,3}\+?$/.test(txt)) continue;
      const sr = s.getBoundingClientRect();
      if (sr.width >= 10 && sr.width <= 42 && sr.height >= 10 && sr.height <= 26) {
        const parsed = parseInt(txt, 10);
        if (Number.isFinite(parsed) && parsed > 0) {
          return txt.endsWith('+') && parsed >= 99 ? 100 : parsed;
        }
      }
    }
    return null;
  }

  // Priority 1: Check if Messenger left-rail "Chats / Đoạn chat" icon exposes a numeric unread badge.
  function readNavRailChatsBadge() {
    if (cachedChatsRailEl && cachedChatsRailEl.isConnected) {
      return parseChatsControlBadge(cachedChatsRailEl);
    }
    cachedChatsRailEl = null;

    const directCandidates = document.querySelectorAll(
      'a[href="/messages/"], a[href^="/messages/?"], [role="tab"]'
    );
    for (const el of directCandidates) {
      const count = parseChatsControlBadge(el);
      if (count !== null) return count;
    }

    // Only scan narrow left icon rail(s), never the wide thread list containing hundreds of aria-labels.
    const navs = document.querySelectorAll('div[role="navigation"]');
    for (const nav of navs) {
      if (nav.offsetWidth <= 0 || nav.offsetWidth > 104) continue;
      const labeled = nav.querySelectorAll('[aria-label]');
      for (const el of labeled) {
        const count = parseChatsControlBadge(el);
        if (count !== null) return count;
      }
    }
    return null;
  }

  function isMessengerUnreadBlueColor(rawColor) {
    const m = /^rgba?\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)(?:\s*,\s*([0-9.]+))?\s*\)$/i.exec(
      rawColor || ''
    );
    if (!m) return false;
    const r = Number(m[1]);
    const g = Number(m[2]);
    const b = Number(m[3]);
    const a = m[4] === undefined ? 1 : Number(m[4]);
    return a >= 0.85 && r <= 110 && g >= 60 && g <= 190 && b >= 200 && b - g >= 20;
  }

  function hasUnreadBlueDot(rowEl, rowRect) {
    const dots = rowEl.querySelectorAll('span, div');
    const minIndex = Math.max(0, dots.length - 180);
    const rightHalfThreshold = rowRect ? rowRect.left + rowRect.width * 0.55 : 0;

    // Reverse scan: Messenger places the unread blue dot near the trailing end of each chat row.
    for (let i = dots.length - 1; i >= minIndex; i -= 1) {
      const el = dots[i];
      if (!el || el.childElementCount > 0) continue;
      if (el.firstChild && (!el.firstChild.nodeValue || el.firstChild.nodeValue.trim() !== '')) {
        continue;
      }

      const w = el.offsetWidth;
      if (w < 6 || w > 16) continue;
      const h = el.offsetHeight;
      if (h < 6 || h > 16 || Math.abs(w - h) > 2) continue;

      const rect = el.getBoundingClientRect();
      if (rowRect && rect.left < rightHalfThreshold) continue;

      const cs = window.getComputedStyle(el);
      if (cs.backgroundImage && cs.backgroundImage !== 'none') continue;
      const br = parseFloat(cs.borderRadius) || 0;
      if (br < rect.width / 2 - 1) continue;

      if (isMessengerUnreadBlueColor(cs.backgroundColor)) {
        return true;
      }
    }

    // SVG blue-dot fallback: strictly match a pure circular <circle> at the far right edge
    // (>= 78% row width), excluding Verified badges (<path>/aria-label/title) and buttons.
    const svgRightEdgeThreshold = rowRect ? rowRect.left + rowRect.width * 0.78 : 0;
    const svgCircles = rowEl.querySelectorAll('circle');
    const svgMinIndex = Math.max(0, svgCircles.length - 40);
    for (let i = svgCircles.length - 1; i >= svgMinIndex; i -= 1) {
      const circle = svgCircles[i];
      if (!circle || circle.closest('button, [role="button"]')) continue;
      const svgOwner = circle.closest('svg');
      if (!svgOwner) continue;
      if (svgOwner.querySelector('img, image, path, polygon, polyline')) continue;

      const svgAria = (
        svgOwner.getAttribute('aria-label') ||
        circle.getAttribute('aria-label') ||
        ''
      ).trim();
      const svgTitleEl = svgOwner.querySelector('title');
      const svgTitleTxt = svgTitleEl ? (svgTitleEl.textContent || '').trim() : '';
      const svgDescriptor = `${svgAria} ${svgTitleTxt}`.trim();
      if (
        svgDescriptor &&
        (/xác\s*minh|verified|tắt\s*thông\s*báo|muted/i.test(svgDescriptor) ||
          !labelIndicatesUnread(svgDescriptor))
      ) {
        continue;
      }

      const rect = circle.getBoundingClientRect();
      if (
        rect.width < 6 ||
        rect.width > 16 ||
        rect.height < 6 ||
        rect.height > 16 ||
        Math.abs(rect.width - rect.height) > 3
      ) {
        continue;
      }
      if (rowRect && rect.left < svgRightEdgeThreshold) continue;

      const cs = window.getComputedStyle(circle);
      const svgCs = window.getComputedStyle(svgOwner);
      if (
        isMessengerUnreadBlueColor(cs.fill) ||
        isMessengerUnreadBlueColor(cs.color) ||
        isMessengerUnreadBlueColor(svgCs.fill) ||
        isMessengerUnreadBlueColor(svgCs.color)
      ) {
        return true;
      }
    }

    return false;
  }

  function parseCssFontWeight(rawWeight) {
    if (!rawWeight) return 400;
    const str = String(rawWeight).trim().toLowerCase();
    if (str === 'bold' || str === 'bolder') return 700;
    const n = parseInt(str, 10);
    return Number.isFinite(n) ? n : 400;
  }

  function labelIndicatesUnread(rawLabel) {
    if (!rawLabel) return false;
    const lower = rawLabel.toLowerCase();
    // Explicitly exclude action buttons on READ threads ("Mark as unread" / "Đánh dấu là chưa đọc").
    if (lower.includes('đánh dấu là chưa đọc') || lower.includes('mark as unread')) {
      return false;
    }
    return (
      lower.includes('đánh dấu là đã đọc') ||
      lower.includes('mark as read') ||
      lower.includes('tin nhắn chưa đọc') ||
      lower.includes('unread message') ||
      lower.includes('chưa đọc') ||
      lower.includes('unread')
    );
  }

  const MSG_DRAFT_PREFIX_RE = /^(?:bản\s+nháp|draft)\b/i;

  function hasUnreadBoldTypography(rowEl, rowRect, linkEl) {
    const scope = linkEl || rowEl;
    if (!scope || !rowRect || rowRect.height <= 0) return false;

    const parts = [];
    const walker = document.createTreeWalker(scope, NodeFilter.SHOW_TEXT);
    let node = walker.nextNode();
    let scanned = 0;
    while (node && scanned < 60) {
      scanned += 1;
      const raw = (node.nodeValue || '').replace(/\s+/g, ' ').trim();
      if (
        raw &&
        raw !== '·' &&
        raw !== '•' &&
        raw !== '–' &&
        raw !== '-' &&
        !MSG_NOISE_TEXT_RE.test(raw) &&
        !MSG_TIME_TOKEN_RE.test(raw)
      ) {
        const parent = node.parentElement;
        if (parent && !parent.closest('button, [role="button"], svg')) {
          const pr = parent.getBoundingClientRect();
          if (pr.width > 0 && pr.height > 0 && pr.left >= rowRect.left + 36) {
            parts.push({ el: parent, text: raw, top: pr.top, left: pr.left });
          }
        }
      }
      node = walker.nextNode();
    }

    if (parts.length === 0) return false;
    parts.sort((a, b) => (Math.abs(a.top - b.top) > 6 ? a.top - b.top : a.left - b.left));

    const titlePart = parts[0];
    if (parseCssFontWeight(window.getComputedStyle(titlePart.el).fontWeight) < 600) {
      return false;
    }

    const lowerHalfMinTop = rowRect.top + rowRect.height * 0.42;
    const snippetParts = parts.filter(
      (p) =>
        p.top >= lowerHalfMinTop &&
        p.top > titlePart.top + 10 &&
        !MSG_DRAFT_PREFIX_RE.test(p.text) &&
        !MSG_TIME_TOKEN_RE.test(p.text)
    );
    if (snippetParts.length === 0) {
      return false;
    }

    for (let i = 0; i < snippetParts.length; i += 1) {
      if (parseCssFontWeight(window.getComputedStyle(snippetParts[i].el).fontWeight) >= 600) {
        return true;
      }
    }
    return false;
  }

  function isRowUnread(rowEl, rowRect, linkEl, opts) {
    if (!rowEl) return false;
    if (labelIndicatesUnread(rowEl.getAttribute('aria-label'))) {
      return true;
    }
    const labeled = rowEl.querySelectorAll('[aria-label]');
    const maxCheck = Math.min(labeled.length, 40);
    for (let i = 0; i < maxCheck; i += 1) {
      if (labelIndicatesUnread(labeled[i].getAttribute('aria-label'))) {
        return true;
      }
    }
    if (hasUnreadBlueDot(rowEl, rowRect)) {
      return true;
    }
    if (opts && opts.isActive) {
      return false;
    }
    const searching =
      opts && typeof opts.isSearching === 'boolean'
        ? opts.isSearching
        : hasActiveMessengerSidebarSearch();
    if (searching) {
      return false;
    }
    return hasUnreadBoldTypography(rowEl, rowRect, linkEl);
  }

  function parseCssRgba(rawColor) {
    const m = /^rgba?\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)(?:\s*,\s*([0-9.]+))?\s*\)$/i.exec(
      rawColor || ''
    );
    if (!m) return null;
    return {
      r: Number(m[1]),
      g: Number(m[2]),
      b: Number(m[3]),
      a: m[4] === undefined ? 1 : Number(m[4]),
    };
  }

  function isNeutralGrayColor(rawColor) {
    const c = parseCssRgba(rawColor);
    if (!c || c.a < 0.35) return false;
    if (c.r >= 245 && c.g >= 245 && c.b >= 245) return false;
    const maxCh = Math.max(c.r, c.g, c.b);
    const minCh = Math.min(c.r, c.g, c.b);
    return maxCh - minCh <= 38;
  }

  function isChromaticAccentColor(rawColor) {
    const c = parseCssRgba(rawColor);
    if (!c || c.a < 0.35) return false;
    const isBlue = isMessengerUnreadBlueColor(rawColor);
    const isGreen = c.g >= 130 && c.g > c.r + 25 && c.g > c.b + 25;
    const isRed = c.r >= 170 && c.r > c.g + 45 && c.r > c.b + 45;
    return isBlue || isGreen || isRed;
  }

  function readQuickRowSnippetIsOutgoing(rowEl, linkEl) {
    const scope = linkEl || rowEl;
    if (!scope) return false;
    const walker = document.createTreeWalker(scope, NodeFilter.SHOW_TEXT);
    let node = walker.nextNode();
    let scanned = 0;
    let skippedTitle = false;
    while (node && scanned < 36) {
      scanned += 1;
      const txt = (node.nodeValue || '').replace(/\s+/g, ' ').trim();
      if (txt && txt !== '·' && txt !== '•' && txt !== '–' && txt !== '-') {
        const parent = node.parentElement;
        if (parent && !parent.closest('button, [role="button"], svg')) {
          if (!skippedTitle) {
            skippedTitle = true;
          } else if (isMessengerOutgoingSnippet(txt)) {
            return true;
          }
        }
      }
      node = walker.nextNode();
    }
    return false;
  }

  // Detects muted Messenger chats/groups via BOTH semantic labels (aria-label/title/<svg><title>)
  // AND Facebook Comet's unlabeled gray bell-slash trailing accessory icon (<svg><path> or <i>),
  // while guarding against Sent/Delivered checkmarks on outgoing chats and Verified badges.
  function isMessengerRowMuted(rowEl, rowRect, linkEl, opts) {
    if (!rowEl) return false;

    const selfAttrs = [
      rowEl.getAttribute('aria-label'),
      rowEl.getAttribute('title'),
      linkEl ? linkEl.getAttribute('aria-label') : '',
      linkEl ? linkEl.getAttribute('title') : '',
    ];
    for (let i = 0; i < selfAttrs.length; i += 1) {
      if (selfAttrs[i] && MSG_MUTED_LABEL_RE.test(selfAttrs[i])) {
        return true;
      }
    }

    const semanticNodes = rowEl.querySelectorAll('[aria-label], [title], svg title, [data-testid]');
    const semLimit = Math.min(semanticNodes.length, 60);
    for (let i = 0; i < semLimit; i += 1) {
      const node = semanticNodes[i];
      if (!node || node.closest('button, [role="button"]')) continue;
      const tag = node.tagName ? node.tagName.toLowerCase() : '';
      const descriptor =
        tag === 'title'
          ? (node.textContent || '').trim()
          : `${node.getAttribute('aria-label') || ''} ${node.getAttribute('title') || ''} ${node.getAttribute('data-testid') || ''}`.trim();
      if (descriptor && MSG_MUTED_LABEL_RE.test(descriptor)) {
        return true;
      }
    }

    // Geometric/visual fallback for Comet's aria-hidden gray bell-slash icon at the right edge.
    const rect = rowRect || rowEl.getBoundingClientRect();
    if (!rect || rect.width < 120 || rect.height < 32) {
      return false;
    }

    const rightZone = rect.left + rect.width * 0.68;
    const rowCenterY = rect.top + rect.height * 0.5;
    const maxCenterDelta = Math.max(12, rect.height * 0.3);

    const icons = rowEl.querySelectorAll('svg, i');
    const startIdx = Math.max(0, icons.length - 32);
    let grayTrailingIcons = 0;

    for (let i = icons.length - 1; i >= startIdx; i -= 1) {
      const icon = icons[i];
      if (!icon || icon.closest('button, [role="button"]')) continue;
      const tag = icon.tagName ? icon.tagName.toLowerCase() : '';
      if (tag === 'svg') {
        if (icon.querySelector('img, image')) continue;
        // Pure circular unread dots only have <circle>; bell-slash always has <path>/<line>/<polyline>.
        if (!icon.querySelector('path, line, polyline')) continue;
      } else if (tag === 'i') {
        if ((icon.textContent || '').trim() !== '') continue;
        const ics = window.getComputedStyle(icon);
        const isCssIcon =
          icon.getAttribute('data-visualcompletion') === 'css-img' ||
          Boolean(ics.backgroundImage && ics.backgroundImage !== 'none');
        if (!isCssIcon) continue;
        if (isChromaticAccentColor(ics.backgroundColor)) continue;
      } else {
        continue;
      }

      const iconTitleEl = tag === 'svg' ? icon.querySelector('title') : null;
      const descriptor = `${icon.getAttribute('aria-label') || ''} ${icon.getAttribute('title') || ''} ${iconTitleEl ? iconTitleEl.textContent || '' : ''}`.trim();
      if (descriptor) {
        if (MSG_MUTED_LABEL_RE.test(descriptor)) return true;
        if (MSG_NON_MUTE_ICON_LABEL_RE.test(descriptor)) continue;
      }

      const ir = icon.getBoundingClientRect();
      if (
        ir.width < 11 ||
        ir.width > 24 ||
        ir.height < 11 ||
        ir.height > 24 ||
        ir.left < rightZone
      ) {
        continue;
      }
      const iconCenterY = ir.top + ir.height * 0.5;
      if (Math.abs(iconCenterY - rowCenterY) > maxCenterDelta) {
        continue;
      }

      if (tag === 'svg') {
        const svgCs = window.getComputedStyle(icon);
        const firstShape = icon.querySelector('path, line, polyline');
        const shapeCs = firstShape ? window.getComputedStyle(firstShape) : null;
        const colorCandidates = [
          shapeCs ? shapeCs.fill : '',
          shapeCs ? shapeCs.stroke : '',
          svgCs.fill,
          svgCs.color,
        ].filter((v) => v && v !== 'none' && v !== 'transparent' && v !== 'rgba(0, 0, 0, 0)');
        if (colorCandidates.some((v) => isChromaticAccentColor(v))) {
          continue;
        }
        const parsedColors = colorCandidates.filter((v) => parseCssRgba(v) !== null);
        if (parsedColors.length > 0 && !parsedColors.some((v) => isNeutralGrayColor(v))) {
          continue;
        }
      }

      grayTrailingIcons += 1;
    }

    if (grayTrailingIcons === 0) return false;

    let isOutgoing = false;
    if (opts && typeof opts.isOutgoing === 'boolean') {
      isOutgoing = opts.isOutgoing;
    } else if (opts && typeof opts.snippet === 'string') {
      isOutgoing = isMessengerOutgoingSnippet(opts.snippet);
    } else {
      isOutgoing = readQuickRowSnippetIsOutgoing(rowEl, linkEl);
    }

    // Incoming rows never show a Sent/Delivered checkmark, so 1 gray trailing icon is the muted bell.
    // Outgoing rows may have a gray Sent/Delivered checkmark, so require >= 2 gray icons without explicit label.
    return isOutgoing ? grayTrailingIcons >= 2 : grayTrailingIcons >= 1;
  }

  const THREAD_LINK_SELECTOR =
    'a[href*="/messages/t/"], a[href*="/messages/e2ee/t/"], a[href*="/e2ee/t/"], a[href^="/t/"], a[href*="facebook.com/t/"], a[href*="messenger.com/t/"]';

  function findWideMessengerNavRoot() {
    if (patchedSidebarEl && patchedSidebarEl.isConnected && patchedSidebarEl.offsetWidth >= 180) {
      return patchedSidebarEl;
    }
    const navs = document.querySelectorAll('div[role="navigation"]');
    let firstWide = null;
    for (let i = 0; i < navs.length; i += 1) {
      const nav = navs[i];
      if (nav.offsetWidth < 180) continue;
      if (!firstWide) firstWide = nav;
      if (nav.querySelector(THREAD_LINK_SELECTOR)) {
        return nav;
      }
    }
    return firstWide;
  }

  function queryMessengerThreadLinks() {
    let links = null;
    if (cachedThreadListRoot) {
      if (cachedThreadListRoot.isConnected) {
        links = cachedThreadListRoot.querySelectorAll(THREAD_LINK_SELECTOR);
        if (links.length === 0) {
          cachedThreadListRoot = null;
        }
      } else {
        cachedThreadListRoot = null;
      }
    }
    if (!links || links.length === 0) {
      const navRoot = findWideMessengerNavRoot();
      if (navRoot) {
        links = navRoot.querySelectorAll(THREAD_LINK_SELECTOR);
      }
      if (!links || links.length === 0) {
        const navs = document.querySelectorAll('div[role="navigation"]');
        for (let i = 0; i < navs.length; i += 1) {
          const nav = navs[i];
          if (nav.offsetWidth < 180 || nav === navRoot) continue;
          const candidate = nav.querySelectorAll(THREAD_LINK_SELECTOR);
          if (candidate.length > 0) {
            links = candidate;
            break;
          }
        }
      }
      if (!links || links.length === 0) {
        links = document.querySelectorAll(THREAD_LINK_SELECTOR);
      }
    }
    return links;
  }

  function countUnreadMessengerThreads() {
    if (!isChatPath(window.location.pathname)) return 0;

    // Ensure threadListObserver is always attached even when nav-rail badge returns early.
    ensureMessengerThreadListObserver();

    // Priority 1: Authoritative numeric badge on Messenger's left Chats nav rail (includes off-screen threads)
    const navBadge = readNavRailChatsBadge();
    if (navBadge !== null) {
      threadListUnreadDirty = false;
      return navBadge;
    }

    // Priority 2: Fallback DOM scan scoped to the cached left thread-list container.
    // Skip redundant 40-row blue-dot scans on 4s idle ticks when threadListObserver saw zero DOM changes
    // (keeping a 16s safety-net fallback for attribute-only read/unread transitions).
    const nowTs = performance.now();
    if (
      observedThreadListRoot &&
      observedThreadListRoot.isConnected &&
      !threadListUnreadDirty &&
      lastSentUnreadCount >= 0 &&
      nowTs - lastPriority2UnreadScanTs < UNREAD_PRIORITY2_SAFETY_MS
    ) {
      return lastSentUnreadCount;
    }

    const mainEl =
      (patchedMainEl && patchedMainEl.isConnected && patchedMainEl) ||
      document.querySelector('div[role="main"]');
    const mainLeft = mainEl ? mainEl.getBoundingClientRect().left : 420;
    // Preserve last valid snapshot when Messenger collapses to its 88px icon rail (titles hidden in DOM).
    if (mainEl && mainLeft < 220) {
      return null;
    }
    const isSplit = mainLeft >= 180;
    const isSearching = hasActiveMessengerSidebarSearch(mainEl, mainLeft);
    if (isSearching) {
      return null;
    }
    const activePathname = normalizeThreadPath(window.location.pathname);
    threadListUnreadDirty = false;
    lastPriority2UnreadScanTs = nowTs;

    const links = queryMessengerThreadLinks();

    const seenThreads = new Set();
    let unreadCount = 0;

    for (const link of links) {
      if (seenThreads.size >= 40) break;
      let threadKey = '';
      try {
        threadKey = normalizeThreadPath(
          new URL(link.getAttribute('href') || '', window.location.href).pathname
        );
      } catch {
        continue;
      }
      if (!threadKey || seenThreads.has(threadKey)) continue;

      const rect = link.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) continue;
      if (isSplit && rect.left >= mainLeft) continue;
      seenThreads.add(threadKey);

      if (!cachedThreadListRoot) {
        const container = link.closest('[role="navigation"]') || link.closest('[role="grid"]');
        if (container && container !== mainEl && (!mainEl || !mainEl.contains(container))) {
          cachedThreadListRoot = container;
          attachThreadListObserver(container);
        }
      }

      const rowEl = link.closest('[role="row"]') || link;
      const rowRect = rowEl.getBoundingClientRect();
      const isActive =
        activePathname === threadKey || link.getAttribute('aria-current') === 'page';
      if (
        isRowUnread(rowEl, rowRect, link, { isActive, isSearching }) &&
        !isMessengerRowMuted(rowEl, rowRect, link)
      ) {
        unreadCount += 1;
      }
    }

    return unreadCount;
  }

  function syncUnreadCount() {
    if (
      isChatPath(window.location.pathname) &&
      getKeptTopBannerOffset() !== lastAppliedKeptBannerOffset
    ) {
      scheduleSync(false, 50);
    }
    const prevCount = lastSentUnreadCount;
    const count = countUnreadMessengerThreads();
    if (count === null || count === prevCount) return;
    lastSentUnreadCount = count;
    sendIpc({ action: 'unread_count', count });
    if (prevCount >= 0 && count > prevCount) {
      scheduleMessengerDomNotifyCheck(400);
    }
  }

  function scheduleUnreadSync(delayMs) {
    if (deferredUnreadTimer) return;
    deferredUnreadTimer = setTimeout(() => {
      deferredUnreadTimer = null;
      syncUnreadCountIfQuiet();
    }, delayMs);
  }

  function syncUnreadCountIfQuiet() {
    const elapsed = performance.now() - lastUserActivityTs;
    if (lastUserActivityTs > 0 && elapsed < USER_QUIET_WINDOW_MS) {
      const waitMs = Math.ceil(USER_QUIET_WINDOW_MS - elapsed) + 40;
      scheduleUnreadSync(waitMs);
      return;
    }
    syncUnreadCount();
  }

  function syncAll(forceLayout) {
    if (!enforceSpaRoute()) return;
    if (!forceLayout && isLayoutHealthy()) {
      return;
    }
    hideBannerAndReclaimLayout(Boolean(forceLayout));
    syncFooter();
  }

  let rafPending = false;
  let debounceTimer = null;

  function scheduleSync(immediate, customDelayMs) {
    if (immediate) {
      if (debounceTimer) {
        clearTimeout(debounceTimer);
        debounceTimer = null;
      }
      if (rafPending) return;
      rafPending = true;
      requestAnimationFrame(() => {
        rafPending = false;
        syncAll(true);
      });
      return;
    }

    if (debounceTimer) return;
    const delay = typeof customDelayMs === 'number' ? customDelayMs : 350;
    debounceTimer = setTimeout(() => {
      debounceTimer = null;
      if (rafPending) return;
      rafPending = true;
      requestAnimationFrame(() => {
        rafPending = false;
        syncAll(false);
      });
    }, delay);
  }

  function isNoiseMutation(mutations) {
    for (const m of mutations) {
      const target = m.target instanceof Element ? m.target : null;
      if (!target) return false;
      // Structural changes outside message composer / virtualized message grid must trigger sync.
      const insideNoise =
        target.closest(
          '[contenteditable="true"], [role="textbox"], [role="grid"], #chathub-archive-hint-pill, #chathub-backfill-pill'
        ) !== null;
      if (!insideNoise) {
        return false;
      }
    }
    return true;
  }

  // SPA navigation guard (history.pushState / history.replaceState) with try/catch safety.
  // Switching chat -> chat stays on a healthy layout and skips the 16-level BFS completely.
  const origPushState = window.history.pushState;
  const origReplaceState = window.history.replaceState;
  let lastKnownPathname = window.location.pathname;

  function onSpaRouteUpdated(prevPathname) {
    const nextPathname = window.location.pathname;
    lastKnownPathname = nextPathname;
    const stayedInChat = isChatPath(prevPathname) && isChatPath(nextPathname);
    if (stayedInChat) {
      // Yield the critical first 220ms of main-thread time to React + E2EE IndexedDB message hydration.
      const crossedE2ee =
        /\/e2ee(\/|$)/i.test(prevPathname || '') !== /\/e2ee(\/|$)/i.test(nextPathname || '');
      scheduleSync(false);
      scheduleCardFlatten(220, [520], crossedE2ee);
      const panelWasOpen = Boolean(cachedInfoPanelEl && cachedInfoPanelEl.isConnected);
      if (panelWasOpen) {
        scheduleInfoPanelSync(260, [600]);
      } else {
        scheduleInfoPanelSync(320);
      }
      threadListUnreadDirty = true;
      ensureMessengerThreadListObserver();
      scheduleUnreadSync(700);
      onMessengerArchiveThreadChange();
      if (unifiedModeActive) {
        scheduleUnifiedScrape(320);
        checkMessengerOverlayYield();
      }
    } else {
      cachedInfoPanelEl = null;
      cachedFlattenedCardEl = null;
      cachedThreadListRoot = null;
      messengerDomNotifyBaseline = null;
      threadListUnreadDirty = true;
      rearmBodyObserver();
      scheduleSync(true);
      scheduleCardFlatten(220, [550, 1000], true);
      scheduleInfoPanelSync(240, [550, 1000]);
      scheduleUnreadSync(700);
      if (isChatPath(nextPathname)) {
        scheduleMessengerDomNotifyCheck(1200);
        onMessengerArchiveThreadChange();
      } else {
        stopMessengerBackfill('thread_changed');
      }
      if (unifiedModeActive) {
        scheduleUnifiedScrape(450);
        checkMessengerOverlayYield();
      }
      scheduleMessengerLightboxDetachSync([80, 280]);
    }
  }

  window.history.pushState = function pushStateWrapper(state, title, url) {
    const prevPathname = window.location.pathname;
    if (url !== undefined && url !== null) {
      try {
        const parsed = new URL(String(url), window.location.href);
        const nextUrl = parsed.toString();
        if (!isAllowedInPageUrl(nextUrl)) {
          return;
        }
        if (isChatPath(parsed.pathname)) {
          lastAllowedChatUrl = nextUrl;
        }
      } catch {
        return origPushState.apply(this, arguments);
      }
    }
    const result = origPushState.apply(this, arguments);
    onSpaRouteUpdated(prevPathname);
    return result;
  };

  window.history.replaceState = function replaceStateWrapper(state, title, url) {
    const prevPathname = window.location.pathname;
    if (url !== undefined && url !== null) {
      try {
        const parsed = new URL(String(url), window.location.href);
        const nextUrl = parsed.toString();
        if (!isAllowedInPageUrl(nextUrl)) {
          return;
        }
        if (isChatPath(parsed.pathname)) {
          lastAllowedChatUrl = nextUrl;
        }
      } catch {
        return origReplaceState.apply(this, arguments);
      }
    }
    const result = origReplaceState.apply(this, arguments);
    onSpaRouteUpdated(prevPathname);
    return result;
  };

  // ---------------------------------------------------------------------------
  // Detached Image Viewer (PA 3+): 7-Gate Click Hook + Native Lightbox Detach
  // ---------------------------------------------------------------------------
  const MAX_PREVIEW_BLOB_BYTES = 20 * 1024 * 1024;
  const MSG_DETACH_BTN_ID = 'chathub-detach-lightbox-btn';
  const MSG_GENERIC_ALT_RE =
    /^(?:ảnh|image|photo|picture|no\s+photo\s+description\s+available|không\s+có\s+mô\s+tả\s+ảnh|có\s+thể\s+là\s+hình\s+ảnh.*|may\s+be\s+an\s+image\s+of.*)$/i;
  const MSG_DURATION_TEXT_RE = /^\d{1,2}:\d{2}(?::\d{2})?$/;
  const MSG_TIMESTAMP_HINT_RE =
    /(?:sendtime|send-time|card-send-time|message-time|timestamp|time-stamp|msg-time)/i;
  const MSG_VIDEO_PLAY_LABEL_RE =
    /\b(?:play(?:\s+video)?|watch\s+video|video\s+player|reel)\b|phát\s*(?:video|lại)|xem\s+video/i;
  const MSG_OVERLAY_CTRL_LABEL_RE =
    /(?:\b(?:play|forward|share|react|reply|download|delete|close|more|menu|pin|unsend|edit)\b|phát\s*(?:video|lại)|chuyển\s*tiếp|chia\s*sẻ|bày\s*tỏ|trả\s*lời|tải\s*xuống|xóa|đóng|tùy\s*chọn|ghim|thu\s*hồi|chỉnh\s*sửa)/i;
  const MSG_STICKER_HINT_RE =
    /(?:emoji\.php|\/images\/emoji|\/stickers?\/|giphy\.com|tenor\.com|\.gif(?:\?|$))/i;
  const MSG_STICKER_LABEL_RE =
    /\b(?:sticker|nhãn\s*dán|emoji|gif|biểu\s*tượng\s*cảm\s*xúc)\b/i;

  function isEditableTarget(el) {
    if (!(el instanceof Element)) return false;
    return Boolean(
      el.closest('input, textarea, select, [contenteditable="true"], [contenteditable=""], [role="textbox"]')
    );
  }

  function isAllowedMessengerPreviewUrl(rawUrl) {
    let parsed;
    try {
      parsed = new URL(rawUrl, window.location.href);
    } catch {
      return false;
    }
    if (parsed.protocol !== 'https:') return false;
    const host = (parsed.hostname || '').toLowerCase();
    if (!host || isRedirectShimHost(host)) return false;
    if (host === 'fbcdn.net' || host.endsWith('.fbcdn.net')) {
      return !parsed.pathname.toLowerCase().includes('/rsrc.php');
    }
    return (
      host === 'fbsbx.com' ||
      host.endsWith('.fbsbx.com') ||
      host === 'facebook.com' ||
      host.endsWith('.facebook.com')
    );
  }

  function pickBestImageSrc(img) {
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

  function extractImageTitleHint(img) {
    const rawAlt = (img.getAttribute('alt') || '').replace(/\s+/g, ' ').trim();
    if (rawAlt && rawAlt.length <= 64 && !MSG_GENERIC_ALT_RE.test(rawAlt)) {
      return rawAlt;
    }
    return undefined;
  }

  function dispatchMessengerImagePreview(img) {
    const src = pickBestImageSrc(img);
    if (!src) return false;
    const title = extractImageTitleHint(img);

    if (src.startsWith('data:image/')) {
      if (/^data:image\/svg/i.test(src)) return false;
      const idx = src.indexOf(';base64,');
      if (idx < 0) return false;
      const b64 = src.slice(idx + 8);
      if (!b64 || b64.length * 0.75 > MAX_PREVIEW_BLOB_BYTES) return false;
      sendIpc({ action: 'open_image_preview', data_base64: b64, title });
      return true;
    }

    if (src.startsWith('blob:')) {
      fetch(src)
        .then((res) => res.blob())
        .then((blob) => {
          if (!blob || blob.size <= 0 || blob.size > MAX_PREVIEW_BLOB_BYTES) return;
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

    if (src.startsWith('https://') && isAllowedMessengerPreviewUrl(src)) {
      sendIpc({ action: 'open_image_preview', url: src, title });
      return true;
    }
    return false;
  }

  function isSmallOverlayControl(el) {
    if (!(el instanceof Element)) return false;
    const ctrl = el.closest('button, [role="button"], [role="menuitem"]');
    if (!ctrl) return false;
    const r = ctrl.getBoundingClientRect();
    if (r.width > 0 && r.height > 0 && r.width <= 76 && r.height <= 76) {
      return true;
    }
    if (r.width > 0 && r.height > 0 && r.width <= 120 && r.height <= 120) {
      const label = `${ctrl.getAttribute('aria-label') || ''} ${ctrl.getAttribute('title') || ''}`;
      if (MSG_OVERLAY_CTRL_LABEL_RE.test(label)) {
        return true;
      }
    }
    return false;
  }

  function findClickedMessengerChatImage(event) {
    if (typeof document.elementsFromPoint === 'function') {
      const stack = document.elementsFromPoint(event.clientX, event.clientY);
      for (let i = 0; i < stack.length && i < 16; i += 1) {
        const el = stack[i];
        if (el instanceof HTMLImageElement) {
          return el;
        }
        if (isSmallOverlayControl(el)) {
          return null;
        }
      }
    }

    if (!(event.target instanceof Element)) return null;
    if (event.target instanceof HTMLImageElement) return event.target;
    if (isSmallOverlayControl(event.target)) return null;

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

  function isCircularAvatarImage(img, rect) {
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
    let cur = img;
    for (let depth = 0; cur && depth < 3; depth += 1) {
      const text = `${cur.getAttribute('aria-label') || ''} ${cur.getAttribute('alt') || ''}`;
      if (/(?:avatar|ảnh\s*đại\s*diện|profile\s*(?:photo|picture))/i.test(text)) {
        return true;
      }
      cur = cur.parentElement;
    }
    return false;
  }

  function isMessengerTimestampNode(el, stopAt) {
    let cur = el;
    while (cur && cur !== stopAt && cur !== document.body) {
      if (cur.tagName === 'TIME') return true;
      const cls = typeof cur.className === 'string' ? cur.className : '';
      const meta = `${cur.id || ''} ${cls} ${cur.getAttribute('data-testid') || ''} ${cur.getAttribute('data-id') || ''}`;
      if (MSG_TIMESTAMP_HINT_RE.test(meta)) return true;
      cur = cur.parentElement;
    }
    return false;
  }

  function hasVideoThumbnailCues(img, rect) {
    const ownLabel = `${img.getAttribute('alt') || ''} ${img.getAttribute('aria-label') || ''}`;
    if (/\b(?:video|reel|clip)\b/i.test(ownLabel)) return true;

    let cur = img.parentElement;
    for (let depth = 0; cur && depth < 4; depth += 1) {
      const cr = cur.getBoundingClientRect();
      if (cr.width > rect.width + 100 || cr.height > rect.height + 100) break;
      if (cur.querySelector('video')) return true;
      const labeled = cur.querySelectorAll('[aria-label], [title]');
      const labeledLimit = Math.min(labeled.length, 24);
      for (let i = 0; i < labeledLimit; i += 1) {
        const node = labeled[i];
        const lbl = `${node.getAttribute('aria-label') || ''} ${node.getAttribute('title') || ''}`;
        if (MSG_VIDEO_PLAY_LABEL_RE.test(lbl)) {
          return true;
        }
      }
      const spans = cur.querySelectorAll('span, div');
      const limit = Math.min(spans.length, 24);
      for (let i = 0; i < limit; i += 1) {
        const el = spans[i];
        if (el.children.length > 0) continue;
        const txt = (el.textContent || '').trim();
        if (!txt || !MSG_DURATION_TEXT_RE.test(txt)) continue;
        if (isMessengerTimestampNode(el, cur)) continue;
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

  function isDetachableMessengerChatImage(img, event) {
    if (!(img instanceof HTMLImageElement)) return false;

    // Gate 7: Never intercept inside native lightbox (user opened it with Option+Click)
    if (hasMessengerFullscreenOverlay()) return false;

    // Gate 1: Strictly inside main chat message viewport; exclude header, panels, popovers, composer
    const mainEl =
      (patchedMainEl && patchedMainEl.isConnected && patchedMainEl) ||
      document.querySelector('div[role="main"]');
    if (!mainEl || !mainEl.contains(img)) return false;
    if (
      img.closest(
        '[role="complementary"], [role="navigation"], [role="dialog"], [role="menu"], [role="listbox"], [role="tooltip"], form, [contenteditable="true"], [role="textbox"]'
      )
    ) {
      return false;
    }
    if (event.clientY < 56) return false;
    const rect = img.getBoundingClientRect();
    if (rect.top < 56 && rect.height < 110) return false;

    // Reject composer draft attachment thumbnails adjacent to the message input box
    let composerCheck = img.parentElement;
    for (let depth = 0; composerCheck && depth < 5 && composerCheck !== mainEl; depth += 1) {
      const role = composerCheck.getAttribute('role') || '';
      if (role === 'row' || role === 'grid' || role === 'log') break;
      if (composerCheck.querySelector('[role="textbox"], [contenteditable="true"]')) {
        return false;
      }
      composerCheck = composerCheck.parentElement;
    }

    // Gate 2: Minimum display & natural image size
    if (rect.width < 90 || rect.height < 90) return false;
    if (img.complete && (img.naturalWidth < 60 || img.naturalHeight < 60)) return false;

    // Gate 3: Exclude avatars
    if (isCircularAvatarImage(img, rect)) return false;

    // Gate 4: Exclude stickers, emoji, animated GIFs
    const src = img.currentSrc || img.getAttribute('src') || '';
    if (!src || MSG_STICKER_HINT_RE.test(src)) return false;
    let stickerEl = img;
    for (let depth = 0; stickerEl && depth < 4 && stickerEl !== mainEl; depth += 1) {
      const label = `${stickerEl.getAttribute('aria-label') || ''} ${stickerEl.getAttribute('alt') || ''}`;
      if (MSG_STICKER_LABEL_RE.test(label)) return false;
      stickerEl = stickerEl.parentElement;
    }

    // Gate 5: Exclude video thumbnails
    if (hasVideoThumbnailCues(img, rect)) return false;

    // Gate 6: Link preview card guard — allow Messenger internal media links,
    // strictly block external domains, l.facebook.com/l.php shims, and non-media FB share cards.
    const anchor = img.closest('a[href]');
    if (anchor) {
      const href = anchor.getAttribute('href') || '';
      if (href && !href.startsWith('#')) {
        let parsed;
        try {
          parsed = new URL(href, window.location.href);
        } catch {
          return false;
        }
        if (isRedirectShimHost(parsed.hostname) || !isTrustedMetaHost(parsed.hostname)) {
          return false;
        }
        const isMediaPath =
          /^\/(?:messenger_media|messages\/media|photo|photos)\b/i.test(parsed.pathname) ||
          parsed.searchParams.has('attachment_id');
        if (!isMediaPath) {
          return false;
        }
      }
    } else {
      let cardEl = img.parentElement;
      for (let depth = 0; cardEl && depth < 3 && cardEl !== mainEl; depth += 1) {
        const cr = cardEl.getBoundingClientRect();
        if (cr.width > rect.width + 80 || cr.height > rect.height + 140) break;
        const cardLink = cardEl.querySelector('a[href]');
        if (cardLink) {
          try {
            const parsed = new URL(cardLink.getAttribute('href') || '', window.location.href);
            if (isRedirectShimHost(parsed.hostname) || !isTrustedMetaHost(parsed.hostname)) {
              return false;
            }
          } catch {}
        }
        cardEl = cardEl.parentElement;
      }
    }

    return true;
  }

  function findMessengerLightboxImage() {
    if (!hasMessengerFullscreenOverlay()) return null;
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    if (vw < 360 || vh < 260) return null;

    // Do not show image detach button when the native lightbox is playing a video.
    const videos = document.querySelectorAll('video');
    for (let i = 0; i < videos.length; i += 1) {
      const vr = videos[i].getBoundingClientRect();
      if (vr.width >= vw * 0.32 && vr.height >= vh * 0.32) {
        return null;
      }
    }

    const mainEl =
      (patchedMainEl && patchedMainEl.isConnected && patchedMainEl) ||
      document.querySelector('div[role="main"]');
    const sidebarRoot =
      (patchedSidebarEl && patchedSidebarEl.isConnected && patchedSidebarEl) ||
      (cachedThreadListRoot && cachedThreadListRoot.isConnected && cachedThreadListRoot) ||
      document.querySelector('div[role="navigation"]');

    const imgs = document.querySelectorAll('img');
    let bestImg = null;
    let bestArea = 0;
    for (let i = 0; i < imgs.length; i += 1) {
      const img = imgs[i];
      if (sidebarRoot && sidebarRoot.contains(img)) continue;
      if (mainEl && mainEl.contains(img) && !/\/(?:messages\/media|messenger_media|photo)\b/i.test(window.location.pathname)) {
        continue;
      }
      const r = img.getBoundingClientRect();
      if (r.width < 140 || r.height < 140) continue;
      if (r.height <= 96 && r.top >= vh - 140) continue;
      if (r.right < vw * 0.2 || r.left > vw * 0.8 || r.bottom < vh * 0.15 || r.top > vh * 0.85) {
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
  }

  function closeMessengerNativeLightbox() {
    const mainEl =
      (patchedMainEl && patchedMainEl.isConnected && patchedMainEl) ||
      document.querySelector('div[role="main"]');
    const closeBtns = document.querySelectorAll(
      '[aria-label*="Đóng" i], [aria-label*="Close" i]'
    );
    for (let i = 0; i < closeBtns.length; i += 1) {
      const b = closeBtns[i];
      if (b.id === MSG_DETACH_BTN_ID || b.id === 'chathub-close-info-btn') continue;
      if (b.closest('[role="complementary"]')) continue;
      if (mainEl && mainEl.contains(b) && !/\/(?:messages\/media|messenger_media|photo)\b/i.test(window.location.pathname)) {
        continue;
      }
      const br = b.getBoundingClientRect();
      if (br.width >= 18 && br.width <= 72 && br.height >= 18 && br.height <= 72 && br.top <= 96) {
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

  function removeMessengerLightboxDetachBtn() {
    const existing = document.getElementById(MSG_DETACH_BTN_ID);
    if (existing) {
      existing.remove();
    }
  }

  function detachMessengerLightboxImage() {
    const lbImg = findMessengerLightboxImage();
    if (!lbImg) return false;
    if (!dispatchMessengerImagePreview(lbImg)) return false;
    removeMessengerLightboxDetachBtn();
    closeMessengerNativeLightbox();
    if (unifiedModeActive) {
      scheduleOverlayYieldCheck([80, 240, 500]);
    }
    scheduleMessengerLightboxDetachSync([100, 320]);
    return true;
  }

  function syncMessengerLightboxDetachBtn() {
    const lbImg = findMessengerLightboxImage();
    const existing = document.getElementById(MSG_DETACH_BTN_ID);
    if (!lbImg) {
      if (existing) existing.remove();
      updateMessengerArchiveHintPill();
      updateMessengerBackfillPill();
      return;
    }
    updateMessengerArchiveHintPill();
    updateMessengerBackfillPill();
    if (existing) return;

    const btn = document.createElement('button');
    btn.id = MSG_DETACH_BTN_ID;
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
        detachMessengerLightboxImage();
      },
      true
    );
    (document.body || document.documentElement).appendChild(btn);
  }

  let messengerLightboxDetachTimers = [];

  function clearMessengerLightboxDetachTimers() {
    for (let i = 0; i < messengerLightboxDetachTimers.length; i += 1) {
      clearTimeout(messengerLightboxDetachTimers[i]);
    }
    messengerLightboxDetachTimers = [];
  }

  function scheduleMessengerLightboxDetachSync(delays) {
    clearMessengerLightboxDetachTimers();
    const list = Array.isArray(delays) ? delays : [delays];
    for (let i = 0; i < list.length; i += 1) {
      messengerLightboxDetachTimers.push(
        setTimeout(() => {
          syncMessengerLightboxDetachBtn();
        }, list[i])
      );
    }
  }

  // Capture-phase click guard for chat photo detach (PA 3+), non-chat Facebook links,
  // explicit external links, and lightweight header-button clicks (Messenger's native `(i)` toggle).
  document.addEventListener(
    'click',
    (event) => {
      if (
        event.target instanceof Element &&
        event.target.closest(`#${MSG_DETACH_BTN_ID}, #chathub-archive-hint-pill, #chathub-backfill-pill`)
      ) {
        return;
      }

      if (
        event.button === 0 &&
        !event.altKey &&
        !event.metaKey &&
        !event.ctrlKey &&
        !event.shiftKey &&
        isChatPath(window.location.pathname)
      ) {
        const chatImg = findClickedMessengerChatImage(event);
        if (chatImg && isDetachableMessengerChatImage(chatImg, event)) {
          if (dispatchMessengerImagePreview(chatImg)) {
            event.preventDefault();
            event.stopPropagation();
            event.stopImmediatePropagation();
            return;
          }
        }
      }

      if (event.target instanceof Element) {
        const clickedBtn = event.target.closest('[role="button"], button');
        if (clickedBtn && clickedBtn.id !== 'chathub-close-info-btn' && event.clientY <= 96) {
          scheduleInfoPanelSync(140, [340, 700]);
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

      if (isTrustedMetaHost(parsed.hostname)) {
        if (!isAllowedFacebookTarget(href)) {
          event.preventDefault();
          event.stopPropagation();
          event.stopImmediatePropagation();
        }
        return;
      }

      if (!isMetaInfraHost(parsed.hostname)) {
        event.preventDefault();
        event.stopPropagation();
        event.stopImmediatePropagation();
        sendIpc({ action: 'open_external', url: parsed.toString() });
      }
    },
    true
  );

  // ---------------------------------------------------------------------------
  // Unified Inbox Integration (Active-Only Diffed Scraping + Lightbox Auto-Yield)
  // ---------------------------------------------------------------------------
  let isTabActiveInApp = true;
  let unifiedModeActive = false;
  let unifiedScrapeTimer = null;
  let unifiedPollTimer = null;
  let lastUnifiedFingerprint = '';
  let lastOverlayYielded = false;
  let messengerScrollResetCount = 0;
  let lastSystemWakeTs = 0;
  let wakeUnreadFollowupTimer = null;
  let wakeUnifiedFollowupTimer = null;

  const MSG_TIME_TOKEN_RE =
    /^(?:vài\s+giây|vừa\s+xong|hôm\s+qua|hôm\s+nay|just\s+now|now|yesterday|today|<1m|\d+\s*(?:giây|phút|phut|giờ|gio|ngày|ngay|tuần|tuan|tháng|thang|năm|nam|s|sec|m|p|min|h|g|hr|d|w|wk|mo|y|yr)|\d{1,2}:\d{2}|\d{1,2}\/\d{1,2}(?:\/\d{2,4})?|\d{1,2}\s+thg\s+\d{1,2}|t[2-7]|cn|thứ\s+[2-7]|chủ\s+nhật|mon|tue|wed|thu|fri|sat|sun)$/i;
  const MSG_NOISE_TEXT_RE =
    /^(?:đang\s+hoạt\s+động|active\s+now|hoạt\s+động\s+\d+.*|đánh\s+dấu.*|mark\s+as.*|tùy\s+chọn.*|menu|more\s+options|chưa\s+đọc|unread)$/i;

  function findMessengerAvatarUrl(rowEl, rowRect) {
    const imgs = rowEl.querySelectorAll('img[src]');
    for (let i = 0; i < imgs.length; i += 1) {
      const img = imgs[i];
      const src = img.getAttribute('src') || '';
      if (!src.startsWith('https://')) continue;
      const r = img.getBoundingClientRect();
      if (r.width >= 20 && r.width <= 76 && r.left <= rowRect.left + 90) {
        return src;
      }
    }
    const svgImages = rowEl.querySelectorAll('image[href], image[xlink\\:href]');
    for (let i = 0; i < svgImages.length; i += 1) {
      const el = svgImages[i];
      const href = el.getAttribute('href') || el.getAttribute('xlink:href') || '';
      if (href.startsWith('https://')) {
        return href;
      }
    }
    return null;
  }

  function extractMessengerRowInfo(rowEl, linkEl, threadPath) {
    const rowRect = rowEl.getBoundingClientRect();
    const textParts = [];
    const walker = document.createTreeWalker(linkEl, NodeFilter.SHOW_TEXT);
    let node = walker.nextNode();
    let scanned = 0;
    while (node && scanned < 80) {
      scanned += 1;
      const raw = (node.nodeValue || '').replace(/\s+/g, ' ').trim();
      if (raw && raw !== '·' && raw !== '•' && raw !== '–' && raw !== '-') {
        const parent = node.parentElement;
        if (
          parent &&
          !parent.closest('button, [role="button"], svg') &&
          !MSG_NOISE_TEXT_RE.test(raw)
        ) {
          const pr = parent.getBoundingClientRect();
          if (pr.width > 0 && pr.height > 0 && pr.left >= rowRect.left + 36) {
            textParts.push({ text: raw, top: pr.top, left: pr.left });
          }
        }
      }
      node = walker.nextNode();
    }

    if (textParts.length === 0) return null;

    // Sort visually top-to-bottom, left-to-right so title is always first.
    textParts.sort((a, b) => (Math.abs(a.top - b.top) > 6 ? a.top - b.top : a.left - b.left));

    const title = textParts[0].text;
    if (!title) return null;

    const rest = textParts.slice(1).map((p) => p.text.replace(/^[·•\s]+/, '').trim()).filter(Boolean);
    let timeLabel = '';
    if (rest.length > 0 && MSG_TIME_TOKEN_RE.test(rest[rest.length - 1])) {
      timeLabel = rest.pop();
    } else if (rest.length > 0) {
      // Handle combined "snippet · 1 phút" inside a single text node.
      const last = rest[rest.length - 1];
      const splitIdx = Math.max(last.lastIndexOf('·'), last.lastIndexOf('•'));
      if (splitIdx >= 0) {
        const tail = last.slice(splitIdx + 1).trim();
        if (MSG_TIME_TOKEN_RE.test(tail)) {
          timeLabel = tail;
          const head = last.slice(0, splitIdx).trim();
          if (head) {
            rest[rest.length - 1] = head;
          } else {
            rest.pop();
          }
        }
      }
    }

    let snippet = rest.join(' ').trim();
    if (!snippet) {
      const emojiImgs = linkEl.querySelectorAll('img[alt]');
      const emojiLimit = Math.min(emojiImgs.length, 12);
      for (let i = 0; i < emojiLimit; i += 1) {
        const img = emojiImgs[i];
        const alt = (img.getAttribute('alt') || '').trim();
        if (!alt || alt.length > 8) continue;
        const ir = img.getBoundingClientRect();
        if (
          ir.width > 0 &&
          ir.width <= 28 &&
          ir.height > 0 &&
          ir.height <= 28 &&
          ir.left >= rowRect.left + 36 &&
          ir.top >= textParts[0].top + 8
        ) {
          snippet = alt;
          break;
        }
      }
    }
    const active =
      normalizeThreadPath(window.location.pathname) === threadPath ||
      linkEl.getAttribute('aria-current') === 'page';
    const unread = isRowUnread(rowEl, rowRect, linkEl, {
      isActive: active,
      isSearching: false,
    });
    const muted = isMessengerRowMuted(rowEl, rowRect, linkEl, {
      snippet,
      isOutgoing: isMessengerOutgoingSnippet(snippet),
    });

    return {
      id: threadPath,
      title,
      snippet,
      time_label: timeLabel,
      avatar_url: findMessengerAvatarUrl(rowEl, rowRect),
      unread,
      unread_count: unread ? 1 : 0,
      muted,
      active,
      pinned: false,
      _top: rowRect.top,
    };
  }

  function hasActiveMessengerSidebarSearch(mainEl, mainLeft) {
    const resolvedMainEl =
      mainEl ||
      (patchedMainEl && patchedMainEl.isConnected && patchedMainEl) ||
      document.querySelector('div[role="main"]');
    const resolvedMainLeft =
      typeof mainLeft === 'number'
        ? mainLeft
        : resolvedMainEl
          ? resolvedMainEl.getBoundingClientRect().left
          : 420;
    const searchInputs = document.querySelectorAll(
      'input[type="search"], input[placeholder*="Tìm kiếm" i], input[placeholder*="Search" i]'
    );
    for (let i = 0; i < searchInputs.length; i += 1) {
      const input = searchInputs[i];
      if (!(input instanceof HTMLInputElement)) continue;
      if (!input.value || input.value.trim() === '') continue;
      if (resolvedMainEl && resolvedMainEl.contains(input)) continue;
      const r = input.getBoundingClientRect();
      if (r.width > 0 && r.left < resolvedMainLeft) {
        return true;
      }
    }
    return false;
  }

  // ---------------------------------------------------------------------------
  // Layer 2 Event-Driven DOM Fallback Notifications (0-idle-CPU)
  // ---------------------------------------------------------------------------
  let messengerDomNotifyBaseline = null;
  let messengerDomNotifyTimer = null;

  const MSG_STALE_TIME_RE =
    /^(?:hôm\s+qua|yesterday|t[2-7]|cn|thứ\s+[2-7]|chủ\s+nhật|mon|tue|wed|thu|fri|sat|sun|\d{1,2}\/\d{1,2}(?:\/\d{2,4})?|\d{1,2}\s+thg\s+\d{1,2}|\d+\s*(?:giờ|gio|ngày|ngay|tuần|tuan|tháng|thang|năm|nam|h|g|hr|hrs|d|w|wk|mo|y|yr))(?:\s+(?:trước|truoc|ago))?$/i;

  function isMessengerOutgoingSnippet(snippet) {
    return MSG_OUTGOING_SNIPPET_RE.test(String(snippet || '').trim());
  }

  function isMessengerStaleTimeLabel(timeLabel) {
    const cleaned = String(timeLabel || '')
      .trim()
      .replace(/^[·•\s]+/, '')
      .trim();
    if (!cleaned) return false;
    return MSG_STALE_TIME_RE.test(cleaned);
  }

  function trimDomNotifyBaseline(map) {
    while (map.size > 80) {
      const oldestKey = map.keys().next().value;
      if (oldestKey === undefined) break;
      map.delete(oldestKey);
    }
  }

  function checkMessengerDomNotifications() {
    if (!isChatPath(window.location.pathname)) {
      messengerDomNotifyBaseline = null;
      return;
    }

    const mainEl =
      (patchedMainEl && patchedMainEl.isConnected && patchedMainEl) ||
      document.querySelector('div[role="main"]');
    const mainLeft = mainEl ? mainEl.getBoundingClientRect().left : 420;
    if (mainEl && mainLeft < 220) {
      return;
    }
    if (hasActiveMessengerSidebarSearch(mainEl, mainLeft)) {
      return;
    }

    const isSplit = mainLeft >= 180;
    const links = queryMessengerThreadLinks();
    const seen = new Set();
    const ordered = [];
    for (let i = 0; i < links.length && ordered.length < 25; i += 1) {
      const link = links[i];
      let threadPath = '';
      try {
        threadPath = normalizeThreadPath(
          new URL(link.getAttribute('href') || '', window.location.href).pathname
        );
      } catch {
        continue;
      }
      if (!threadPath || seen.has(threadPath)) continue;
      const rect = link.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) continue;
      if (isSplit && rect.left >= mainLeft) continue;
      seen.add(threadPath);
      const rowEl = link.closest('[role="row"]') || link;
      const rowRect = rowEl.getBoundingClientRect();
      ordered.push({ rowEl, link, threadPath, top: rowRect.top });
    }

    if (ordered.length === 0) return;
    ordered.sort((a, b) => a.top - b.top);

    // First snapshot establishes baseline only — never emit notifications on initial hydration.
    if (messengerDomNotifyBaseline === null) {
      messengerDomNotifyBaseline = new Map();
      for (let i = 0; i < ordered.length; i += 1) {
        const entry = ordered[i];
        const info = extractMessengerRowInfo(entry.rowEl, entry.link, entry.threadPath);
        if (!info) continue;
        messengerDomNotifyBaseline.set(info.id, {
          title: info.title,
          snippet: info.snippet,
          timeLabel: info.time_label,
          unread: info.unread,
        });
      }
      trimDomNotifyBaseline(messengerDomNotifyBaseline);
      return;
    }

    // Event-driven top-3 inspection only (bounded O(1) work).
    const activeMeta = getActiveMessengerThreadMeta();
    const topLimit = Math.min(ordered.length, 3);
    for (let i = 0; i < topLimit; i += 1) {
      const entry = ordered[i];
      const info = extractMessengerRowInfo(entry.rowEl, entry.link, entry.threadPath);
      if (!info) continue;
      const prev = messengerDomNotifyBaseline.get(info.id);

      if (!info.muted && info.unread && !isMessengerOutgoingSnippet(info.snippet)) {
        const isFreshChange = prev
          ? !prev.unread || (Boolean(info.snippet) && info.snippet !== prev.snippet)
          : !isMessengerStaleTimeLabel(info.time_label);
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

      messengerDomNotifyBaseline.set(info.id, {
        title: info.title,
        snippet: info.snippet,
        timeLabel: info.time_label,
        unread: info.unread,
      });
    }
    trimDomNotifyBaseline(messengerDomNotifyBaseline);
  }

  function scheduleMessengerDomNotifyCheck(delayMs) {
    if (messengerDomNotifyTimer) return;
    const wait = typeof delayMs === 'number' ? delayMs : 400;
    messengerDomNotifyTimer = setTimeout(() => {
      messengerDomNotifyTimer = null;
      checkMessengerDomNotifications();
    }, wait);
  }

  function isVerticalScroller(el) {
    if (!el || el === document.body || el === document.documentElement) return false;
    if (el.clientHeight < 160 || el.scrollHeight <= el.clientHeight + 20) return false;
    const oy = window.getComputedStyle(el).overflowY;
    return oy === 'auto' || oy === 'scroll' || oy === 'overlay' || el.scrollTop > 0;
  }

  function findMessengerListScroller(root, sampleLink) {
    if (sampleLink) {
      let cur = sampleLink.parentElement;
      let depth = 0;
      while (cur && cur !== document.body && cur !== document.documentElement && depth < 12) {
        if (isVerticalScroller(cur)) return cur;
        if (cur === root) break;
        cur = cur.parentElement;
        depth += 1;
      }
    }
    if (!root) return null;
    if (isVerticalScroller(root)) return root;
    const divs = root.querySelectorAll('div');
    const limit = Math.min(divs.length, 60);
    for (let i = 0; i < limit; i += 1) {
      if (isVerticalScroller(divs[i])) return divs[i];
    }
    return null;
  }

  function scrapeMessengerThreads() {
    if (!isChatPath(window.location.pathname)) {
      const isAuth =
        /\/(login|checkpoint|two_step_verification|recover)/i.test(window.location.pathname) ||
        Boolean(document.querySelector('input[type="password"]'));
      return {
        status: isAuth ? 'auth' : 'loading',
        threads: [],
      };
    }

    const mainEl =
      (patchedMainEl && patchedMainEl.isConnected && patchedMainEl) ||
      document.querySelector('div[role="main"]');
    const mainLeft = mainEl ? mainEl.getBoundingClientRect().left : 420;
    // Preserve last valid snapshot when Messenger collapses to its 88px icon rail (titles hidden in DOM).
    if (mainEl && mainLeft < 220) {
      return null;
    }
    // Preserve baseline while user has an active sidebar search query.
    if (hasActiveMessengerSidebarSearch(mainEl, mainLeft)) {
      return null;
    }
    const isSplit = mainLeft >= 180;

    const links = queryMessengerThreadLinks();

    if (unifiedModeActive) {
      const listRoot =
        (cachedThreadListRoot && cachedThreadListRoot.isConnected && cachedThreadListRoot) ||
        findWideMessengerNavRoot();
      const scroller = findMessengerListScroller(
        listRoot,
        links && links.length > 0 ? links[0] : null
      );
      if (scroller) {
        if (scroller.scrollTop > 24) {
          if (messengerScrollResetCount < 2) {
            messengerScrollResetCount += 1;
            scroller.scrollTop = 0;
            scheduleUnifiedScrape(120, true);
            return null;
          }
        } else {
          messengerScrollResetCount = 0;
        }
      } else {
        messengerScrollResetCount = 0;
      }
    }

    const seen = new Set();
    const items = [];
    for (let i = 0; i < links.length && items.length < 30; i += 1) {
      const link = links[i];
      let threadPath = '';
      try {
        threadPath = normalizeThreadPath(
          new URL(link.getAttribute('href') || '', window.location.href).pathname
        );
      } catch {
        continue;
      }
      if (!threadPath || seen.has(threadPath)) continue;

      const rect = link.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) continue;
      if (isSplit && rect.left >= mainLeft) continue;
      seen.add(threadPath);

      if (!cachedThreadListRoot) {
        const container = link.closest('[role="navigation"]') || link.closest('[role="grid"]');
        if (container && container !== mainEl) {
          cachedThreadListRoot = container;
          attachThreadListObserver(container);
        }
      }

      const rowEl = link.closest('[role="row"]') || link;
      const info = extractMessengerRowInfo(rowEl, link, threadPath);
      if (info) {
        items.push(info);
      }
    }

    // Preserve exact visual top-to-bottom order even when React virtualizer reuses DOM nodes.
    items.sort((a, b) => a._top - b._top);
    const cleaned = items.map(({ _top, ...rest }) => rest);

    return {
      status: cleaned.length > 0 ? 'ready' : 'loading',
      threads: cleaned,
    };
  }

  function hasMessengerFullscreenOverlay() {
    if (/\/(?:messages\/media|messenger_media|photo)\b/i.test(window.location.pathname)) {
      return true;
    }
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    if (vw < 400 || vh < 300) return false;

    const sidebarRoot =
      (patchedSidebarEl && patchedSidebarEl.isConnected && patchedSidebarEl) ||
      (cachedThreadListRoot && cachedThreadListRoot.isConnected && cachedThreadListRoot) ||
      document.querySelector('div[role="navigation"]');

    const dialogs = document.querySelectorAll('[role="dialog"]');
    for (let i = 0; i < dialogs.length; i += 1) {
      const d = dialogs[i];
      if (sidebarRoot && d.contains(sidebarRoot)) continue;
      const r = d.getBoundingClientRect();
      if (r.left <= 80 && r.width >= vw * 0.62 && r.height >= vh * 0.55) {
        return true;
      }
    }

    // Class-agnostic native hit-test: if Messenger's sidebar exists in split view,
    // check whether a full-viewport lightbox/backdrop is physically occluding the left column.
    if (sidebarRoot && sidebarRoot.isConnected) {
      const sr = sidebarRoot.getBoundingClientRect();
      if (sr.width >= 180 && sr.height >= vh * 0.5 && sr.left <= 40) {
        const probeX = Math.min(Math.max(Math.round(sr.left + 44), 24), Math.round(sr.right - 24));
        const probeY = Math.round(vh * 0.5);
        const hit = document.elementFromPoint(probeX, probeY);
        if (hit && !sidebarRoot.contains(hit) && !hit.contains(sidebarRoot)) {
          let cur = hit;
          let depth = 0;
          while (cur && cur !== document.body && cur !== document.documentElement && depth < 12) {
            if (cur.contains(sidebarRoot)) break;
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

    // Fallback: Messenger's photo/video lightbox places a download button in the top-right portal chrome
    // outside div[role="main"] and the info panel (`[role="complementary"]`).
    const mainEl =
      (patchedMainEl && patchedMainEl.isConnected && patchedMainEl) ||
      document.querySelector('div[role="main"]');
    const dlBtns = document.querySelectorAll(
      '[aria-label*="tải xuống" i], [aria-label*="download" i], a[download]'
    );
    for (let i = 0; i < dlBtns.length; i += 1) {
      const b = dlBtns[i];
      if (mainEl && mainEl.contains(b)) continue;
      if (cachedInfoPanelEl && cachedInfoPanelEl.isConnected && cachedInfoPanelEl.contains(b)) {
        continue;
      }
      if (b.closest('[role="complementary"]')) continue;
      const br = b.getBoundingClientRect();
      if (
        br.width >= 18 &&
        br.width <= 72 &&
        br.height >= 18 &&
        br.height <= 72 &&
        br.top >= 0 &&
        br.top <= 96 &&
        br.right >= vw - 220
      ) {
        return true;
      }
    }

    return false;
  }

  const nudgedPopovers = new Map();

  function restorePopoverNudge(el) {
    if (!el || !el.style) return;
    const saved = nudgedPopovers.get(el);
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
    nudgedPopovers.delete(el);
  }

  function restoreNudgedPopovers() {
    for (const el of Array.from(nudgedPopovers.keys())) {
      restorePopoverNudge(el);
    }
    nudgedPopovers.clear();
  }

  function hasFloatingPosition(el, stopA, stopB) {
    let cur = el;
    let depth = 0;
    while (cur && cur !== document.body && cur !== document.documentElement && depth < 4) {
      if ((stopA && cur.contains(stopA)) || (stopB && cur.contains(stopB))) return false;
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

  function nudgePopoverElement(el, mainLeft, vw, vh, sidebarRoot, mainEl, directTarget) {
    if (!(el instanceof Element) || !el.isConnected) return false;
    if (sidebarRoot && (sidebarRoot.contains(el) || el.contains(sidebarRoot))) return false;
    if (mainEl && el.contains(mainEl)) return false;

    // Climb to the outermost bounded floating popover container (so shadows & pointers move together),
    // except when directly re-validating an already-nudged element.
    let target = el;
    if (!directTarget) {
      let cur = el.parentElement;
      let depth = 0;
      while (cur && cur !== document.body && cur !== document.documentElement && depth < 10) {
        if (sidebarRoot && cur.contains(sidebarRoot)) break;
        if (mainEl && cur.contains(mainEl)) break;
        const cr = cur.getBoundingClientRect();
        if (cr.width > 640 || cr.height > vh - 36) break;
        if (cr.width >= 48 && cr.height >= 28) {
          target = cur;
        }
        cur = cur.parentElement;
        depth += 1;
      }
    }

    if (!hasFloatingPosition(target, sidebarRoot, mainEl)) {
      if (nudgedPopovers.has(target)) restorePopoverNudge(target);
      return false;
    }

    const r = target.getBoundingClientRect();
    if (r.width < 48 || r.width > 640 || r.height < 28 || r.height > vh - 36) {
      if (nudgedPopovers.has(target)) restorePopoverNudge(target);
      return false;
    }

    const prevDx = parseFloat(target.dataset.chathubNudgeDx || '0') || 0;
    const baseLeft = r.left - prevDx;
    const baseRight = r.right - prevDx;

    // Self-heal if React reused the portal node on the right side without overhanging.
    if (baseLeft >= mainLeft + 2 || baseLeft < -120 || baseRight <= 16) {
      if (prevDx !== 0 || nudgedPopovers.has(target)) {
        restorePopoverNudge(target);
      }
      return false;
    }

    const needed = Math.ceil(mainLeft + 12 - baseLeft);
    const maxShift = Math.max(0, Math.floor(vw - 12 - baseRight));
    const nextDx = Math.min(440, Math.min(needed, maxShift));
    if (nextDx <= 0) {
      if (prevDx !== 0 || nudgedPopovers.has(target)) {
        restorePopoverNudge(target);
      }
      return false;
    }

    let saved = nudgedPopovers.get(target);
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
      nudgedPopovers.set(target, saved);
    }

    if (nextDx !== prevDx) {
      const xExpr = saved.baseX ? `calc(${saved.baseX} + ${nextDx}px)` : `${nextDx}px`;
      target.dataset.chathubNudgeDx = String(nextDx);
      target.style.setProperty('translate', `${xExpr} ${saved.baseY}`, 'important');
    }
    return true;
  }

  function nudgeMessengerOverhangingPopovers() {
    if (!unifiedModeActive || lastOverlayYielded) return;
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    if (vw < 600 || vh < 320) return;

    const mainEl =
      (patchedMainEl && patchedMainEl.isConnected && patchedMainEl) ||
      document.querySelector('div[role="main"]');
    if (!mainEl) return;
    const mainLeft = Math.round(mainEl.getBoundingClientRect().left);
    if (mainLeft < 220 || mainLeft > 560) {
      restoreNudgedPopovers();
      return;
    }

    const sidebarRoot =
      (patchedSidebarEl && patchedSidebarEl.isConnected && patchedSidebarEl) ||
      (cachedThreadListRoot && cachedThreadListRoot.isConnected && cachedThreadListRoot) ||
      document.querySelector('div[role="navigation"]');

    // Clean up detached entries and re-validate existing nudged portals against reuse drift.
    for (const el of Array.from(nudgedPopovers.keys())) {
      if (!el || !el.isConnected) {
        nudgedPopovers.delete(el);
      } else {
        nudgePopoverElement(el, mainLeft, vw, vh, sidebarRoot, mainEl, true);
      }
    }

    // 1. Check ARIA popovers (Sticker/GIF/Emoji/Reaction/Context Menu/Mention dialogs).
    const popovers = document.querySelectorAll('[role="dialog"], [role="menu"], [role="listbox"]');
    for (let i = 0; i < popovers.length; i += 1) {
      nudgePopoverElement(popovers[i], mainLeft, vw, vh, sidebarRoot, mainEl);
    }

    // 2. Role-agnostic hit-test just left of the divider line to catch non-ARIA composer/message popovers.
    const probeX = Math.max(20, mainLeft - 14);
    const probeYs = [vh - 90, vh - 170, vh - 270, vh - 380, Math.round(vh * 0.35)];
    for (let i = 0; i < probeYs.length; i += 1) {
      const py = probeYs[i];
      if (py < 24 || py > vh - 24) continue;
      const hit = document.elementFromPoint(probeX, py);
      if (hit && (!sidebarRoot || !sidebarRoot.contains(hit))) {
        nudgePopoverElement(hit, mainLeft, vw, vh, sidebarRoot, mainEl);
      }
    }
  }

  function checkMessengerOverlayYield() {
    const yielded = unifiedModeActive ? hasMessengerFullscreenOverlay() : false;
    if (yielded !== lastOverlayYielded) {
      lastOverlayYielded = yielded;
      sendIpc({ action: 'overlay_yield', yielded });
    }
    if (unifiedModeActive && !yielded) {
      nudgeMessengerOverhangingPopovers();
    }
  }

  let unifiedScrapeBypassQuiet = false;

  function pushMessengerUnifiedSnapshot(force, bypassQuiet) {
    if (!unifiedModeActive) return;
    const elapsed = performance.now() - lastUserActivityTs;
    if (!force && !bypassQuiet && lastUserActivityTs > 0 && elapsed < USER_QUIET_WINDOW_MS) {
      scheduleUnifiedScrape(Math.ceil(USER_QUIET_WINDOW_MS - elapsed) + 60);
      return;
    }
    const snapshot = scrapeMessengerThreads();
    if (!snapshot) return;
    const fp = nativeStringify(snapshot);
    if (!force && fp === lastUnifiedFingerprint) return;
    lastUnifiedFingerprint = fp;
    sendIpc({
      action: 'threads_snapshot',
      status: snapshot.status,
      threads: snapshot.threads,
    });
  }

  function scheduleUnifiedScrape(delayMs, bypassQuiet) {
    if (!unifiedModeActive) return;
    if (bypassQuiet) {
      unifiedScrapeBypassQuiet = true;
    }
    if (unifiedScrapeTimer) return;
    unifiedScrapeTimer = setTimeout(() => {
      unifiedScrapeTimer = null;
      const shouldBypass = unifiedScrapeBypassQuiet;
      unifiedScrapeBypassQuiet = false;
      pushMessengerUnifiedSnapshot(false, shouldBypass);
    }, delayMs);
  }

  let overlayCheckTimers = [];

  function clearOverlayCheckTimers() {
    for (let i = 0; i < overlayCheckTimers.length; i += 1) {
      clearTimeout(overlayCheckTimers[i]);
    }
    overlayCheckTimers = [];
  }

  function stopUnifiedPolling() {
    unifiedScrapeBypassQuiet = false;
    messengerScrollResetCount = 0;
    if (unifiedScrapeTimer) {
      clearTimeout(unifiedScrapeTimer);
      unifiedScrapeTimer = null;
    }
    if (unifiedPollTimer) {
      clearInterval(unifiedPollTimer);
      unifiedPollTimer = null;
    }
    if (wakeUnifiedFollowupTimer) {
      clearTimeout(wakeUnifiedFollowupTimer);
      wakeUnifiedFollowupTimer = null;
    }
    clearOverlayCheckTimers();
  }

  function scheduleOverlayYieldCheck(delays) {
    if (!unifiedModeActive) return;
    clearOverlayCheckTimers();
    const list = Array.isArray(delays) ? delays : [delays];
    for (let i = 0; i < list.length; i += 1) {
      overlayCheckTimers.push(
        setTimeout(() => {
          checkMessengerOverlayYield();
        }, list[i])
      );
    }
  }

  document.addEventListener(
    'click',
    (event) => {
      if (
        cachedThreadListRoot &&
        cachedThreadListRoot.isConnected &&
        event.target instanceof Node &&
        cachedThreadListRoot.contains(event.target)
      ) {
        threadListUnreadDirty = true;
      }
      if (event.target instanceof Element && isChatPath(window.location.pathname)) {
        const sendBtn = event.target.closest('button, [role="button"]');
        if (sendBtn && !sendBtn.closest('#chathub-archive-hint-pill, #chathub-backfill-pill')) {
          const mainEl = findBestMessengerMainEl();
          if (mainEl && mainEl.contains(sendBtn) && !sendBtn.closest('[role="complementary"], [role="navigation"]')) {
            const lbl = `${sendBtn.getAttribute('aria-label') || ''} ${sendBtn.getAttribute('title') || ''}`.trim();
            const r = sendBtn.getBoundingClientRect();
            const isSendCue =
              /^(?:gửi|send|nhấn\s+enter\s+để\s+gửi|press\s+enter\s+to\s+send|gửi\s+lượt\s+thích|send\s+a\s+like)/i.test(
                lbl
              ) ||
              (r.width > 0 &&
                r.width <= 64 &&
                r.height > 0 &&
                r.height <= 64 &&
                r.bottom >= window.innerHeight - 130 &&
                r.left >= window.innerWidth * 0.4);
            if (isSendCue) {
              scheduleMessengerArchiveRetries([450, 1300]);
            }
          }
        }
      }
      if (unifiedModeActive) scheduleOverlayYieldCheck([25, 110, 260, 550]);
      scheduleMessengerLightboxDetachSync([80, 260, 560]);
    },
    { capture: true, passive: true }
  );
  document.addEventListener(
    'contextmenu',
    () => {
      if (unifiedModeActive) scheduleOverlayYieldCheck([25, 110, 260]);
    },
    { capture: true, passive: true }
  );
  let lastTriggerInputTs = 0;
  document.addEventListener(
    'input',
    (event) => {
      if (!unifiedModeActive) return;
      const inserted = typeof event.data === 'string' ? event.data : '';
      if (!inserted || !/[@/:]/.test(inserted)) return;
      const now = performance.now();
      if (now - lastTriggerInputTs < 120) return;
      lastTriggerInputTs = now;
      scheduleOverlayYieldCheck([30, 140]);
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
        !isEditableTarget(event.target) &&
        !isEditableTarget(document.activeElement)
      ) {
        if (document.getElementById(MSG_DETACH_BTN_ID) || findMessengerLightboxImage()) {
          if (detachMessengerLightboxImage()) {
            event.preventDefault();
            event.stopPropagation();
            return;
          }
        }
      }
      if (event.key === 'Escape' || event.key === 'ArrowLeft' || event.key === 'ArrowRight') {
        scheduleMessengerLightboxDetachSync([80, 260]);
      }
    },
    true
  );
  window.addEventListener(
    'keydown',
    (event) => {
      if (event.key === 'Enter' && !event.shiftKey && !event.isComposing && isEditableTarget(event.target)) {
        scheduleMessengerArchiveCapture(550);
      }
      if (!unifiedModeActive) return;
      if (event.key === 'Escape') {
        scheduleOverlayYieldCheck([60, 220]);
      } else if (event.key === 'Enter' && !event.shiftKey && !event.isComposing) {
        scheduleUnifiedScrape(380, true);
      }
    },
    { capture: true, passive: true }
  );

  window.__chathubSetActive = (active) => {
    const wasActive = isTabActiveInApp;
    isTabActiveInApp = Boolean(active);
    if (!isTabActiveInApp && wasActive) {
      captureMessengerVisibleMessages(false);
    }
    if (isTabActiveInApp && !wasActive) {
      threadListUnreadDirty = true;
      scheduleUnreadSync(150);
      scheduleMessengerArchiveCapture(450);
      if (unifiedModeActive) {
        scheduleUnifiedScrape(220, true);
      }
    }
  };

  window.__chathubOnSystemWake = () => {
    const now = performance.now();
    if (lastSystemWakeTs > 0 && now - lastSystemWakeTs < 1500) return;
    lastSystemWakeTs = now;

    lastUnifiedFingerprint = '';
    threadListUnreadDirty = true;
    messengerScrollResetCount = 0;

    if (navigator.onLine !== false) {
      try {
        window.dispatchEvent(new Event('online'));
      } catch {}
    }
    updateOnlineStatusUi();

    scheduleUnreadSync(200);
    if (wakeUnreadFollowupTimer) {
      clearTimeout(wakeUnreadFollowupTimer);
    }
    wakeUnreadFollowupTimer = setTimeout(() => {
      wakeUnreadFollowupTimer = null;
      threadListUnreadDirty = true;
      scheduleUnreadSync(50);
    }, 2600);

    if (unifiedModeActive) {
      scheduleUnifiedScrape(350, true);
      if (wakeUnifiedFollowupTimer) {
        clearTimeout(wakeUnifiedFollowupTimer);
      }
      wakeUnifiedFollowupTimer = setTimeout(() => {
        wakeUnifiedFollowupTimer = null;
        if (unifiedModeActive) {
          lastUnifiedFingerprint = '';
          scheduleUnifiedScrape(50, true);
        }
      }, 2800);
    }
  };

  window.__chathubRefreshUnified = () => {
    if (unifiedModeActive) {
      pushMessengerUnifiedSnapshot(false);
    }
  };

  window.__chathubSetUnifiedActive = (enabled) => {
    const next = Boolean(enabled);
    if (next) {
      const mainEl =
        (patchedMainEl && patchedMainEl.isConnected && patchedMainEl) ||
        document.querySelector('div[role="main"]');
      if (mainEl) {
        reportMessengerSidebarWidth(mainEl, true);
      }
    }
    if (unifiedModeActive === next) {
      if (next) {
        pushMessengerUnifiedSnapshot(true);
        checkMessengerOverlayYield();
      }
      return;
    }
    unifiedModeActive = next;
    if (unifiedModeActive) {
      stopUnifiedPolling();
      lastUnifiedFingerprint = '';
      pushMessengerUnifiedSnapshot(true);
      checkMessengerOverlayYield();
      unifiedPollTimer = setInterval(() => {
        if (!unifiedModeActive) return;
        pushMessengerUnifiedSnapshot(false);
        checkMessengerOverlayYield();
      }, 2400);
    } else {
      stopUnifiedPolling();
      restoreNudgedPopovers();
      checkMessengerOverlayYield();
    }
  };

  window.__chathubOpenThread = (threadId, fallbackTitle) => {
    const rawId = typeof threadId === 'string' ? threadId.trim() : '';
    const normalized = rawId ? normalizeThreadPath(rawId) : '';
    const hasValidPath = Boolean(normalized && THREAD_PATH_RE.test(normalized));
    const targetTitleKey = normalizeMessengerTitleKey(fallbackTitle);
    if (!hasValidPath && !targetTitleKey) return false;

    const links = queryMessengerThreadLinks();
    if (hasValidPath) {
      for (let i = 0; i < links.length; i += 1) {
        const link = links[i];
        try {
          const p = normalizeThreadPath(
            new URL(link.getAttribute('href') || '', window.location.href).pathname
          );
          if (p === normalized) {
            link.click();
            if (unifiedModeActive) {
              scheduleUnifiedScrape(350);
            }
            return true;
          }
        } catch {}
      }
    }

    if (targetTitleKey) {
      const limit = Math.min(links.length, 40);
      for (let i = 0; i < limit; i += 1) {
        const link = links[i];
        const linkTitleKey = normalizeMessengerTitleKey(readQuickLinkTitle(link));
        if (linkTitleKey && linkTitleKey === targetTitleKey) {
          link.click();
          if (unifiedModeActive) {
            scheduleUnifiedScrape(350);
          }
          return true;
        }
      }
    }

    // Fallback when the thread was scrolled out of React's virtualized list (strict regex guard preserved).
    if (!hasValidPath) return false;
    try {
      window.location.assign(new URL(normalized, window.location.origin).toString());
      return true;
    } catch {
      return false;
    }
  };

  window.__chathubFocusSearch = (query) => {
    const searchInput = document.querySelector(
      'input[type="search"], input[placeholder*="Tìm kiếm" i], input[placeholder*="Search" i]'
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

  // Adaptive unread polling (4s visible, 8s hidden) gated by the 700ms user-activity quiet window.
  function scheduleUnreadPoll() {
    const delay = document.hidden ? 8000 : 4000;
    setTimeout(() => {
      syncUnreadCountIfQuiet();
      scheduleUnreadPoll();
    }, delay);
  }
  scheduleUnreadPoll();

  window.addEventListener('popstate', () => {
    threadListUnreadDirty = true;
    onSpaRouteUpdated(lastKnownPathname);
  });
  document.addEventListener('visibilitychange', () => {
    if (document.hidden) {
      captureMessengerVisibleMessages(false);
    } else {
      threadListUnreadDirty = true;
      scheduleUnreadSync(200);
      scheduleMessengerArchiveCapture(450);
      if (unifiedModeActive) {
        scheduleUnifiedScrape(250);
      }
    }
  });
  window.addEventListener(
    'resize',
    () => {
      scheduleSync(false, 120);
      scheduleCardFlatten(180, null, true);
      scheduleInfoPanelSync(160);
      updateMessengerArchiveHintPill();
      updateMessengerBackfillPill();
    },
    { passive: true }
  );
  window.addEventListener('focus', () => {
    if (isChatPath(window.location.pathname)) {
      scheduleMessengerArchiveCapture(420);
    }
  });
  window.addEventListener('load', () => {
    syncAll(true);
    const mainEl = findBestMessengerMainEl();
    if (mainEl) {
      reportMessengerSidebarWidth(mainEl, true);
    }
    scheduleCardFlatten(220, [600, 1300], true);
    scheduleInfoPanelSync(220, [550, 1000]);
    ensureMessengerThreadListObserver();
    scheduleUnreadSync(500);
    scheduleMessengerDomNotifyCheck(1200);
    scheduleMessengerArchiveRetries([600, 1600, 3200, 5500], true);
    updateOnlineStatusUi();
  });
  window.addEventListener('online', updateOnlineStatusUi);
  window.addEventListener('offline', updateOnlineStatusUi);

  syncLockStyle();

  // Structural observer lifecycle:
  // While bootstrapping or off-chat, observe document.body (subtree: true) to catch initial mount.
  // Once patchedMainEl is mounted & healthy on a chat page, DISCONNECT the global subtree observer
  // so loading/scrolling thousands of messages inside div[role="main"] allocates ZERO WebKit C++
  // MutationRecord objects — instead only observe patchedMainEl.parentElement with subtree: false.
  let bodyObserver = null;
  let bodyObserverActive = false;
  let mainParentObserver = null;
  let observedMainParent = null;

  function rearmBodyObserver() {
    if (!document.body || bodyObserverActive) return;
    if (!bodyObserver) {
      bodyObserver = new MutationObserver((mutations) => {
        if (debounceTimer || rafPending) return;
        if (isNoiseMutation(mutations)) return;
        scheduleSync(false);
      });
    }
    bodyObserver.observe(document.body, { childList: true, subtree: true });
    bodyObserverActive = true;
  }

  function disarmBodyObserver() {
    if (bodyObserver && bodyObserverActive) {
      bodyObserver.disconnect();
      bodyObserverActive = false;
    }
  }

  function syncStructuralObservers() {
    if (
      isChatPath(window.location.pathname) &&
      isLayoutHealthy() &&
      patchedMainEl &&
      patchedMainEl.isConnected &&
      patchedMainEl.parentElement
    ) {
      disarmBodyObserver();
      const parent = patchedMainEl.parentElement;
      if (observedMainParent !== parent) {
        if (mainParentObserver) {
          mainParentObserver.disconnect();
        }
        observedMainParent = parent;
        mainParentObserver = new MutationObserver(() => {
          if (!patchedMainEl || !patchedMainEl.isConnected || !isLayoutHealthy()) {
            cachedFlattenedCardEl = null;
            rearmBodyObserver();
            scheduleSync(false);
          }
        });
        // Observe the short ancestor chain up to document.body with subtree: false (~4-6 shell nodes):
        // catches ancestor unmounts/breakpoint swaps while still allocating ZERO MutationRecords
        // when thousands of messages load or scroll inside div[role="main"].
        let cur = parent;
        let depth = 0;
        while (cur && cur !== document.documentElement && depth < 10) {
          mainParentObserver.observe(cur, { childList: true, subtree: false });
          if (cur === document.body) break;
          cur = cur.parentElement;
          depth += 1;
        }
      }
    } else {
      if (mainParentObserver) {
        mainParentObserver.disconnect();
        observedMainParent = null;
      }
      rearmBodyObserver();
    }
  }

  function attachBodyObserver() {
    syncStructuralObservers();
  }

  if (document.readyState === 'loading') {
    window.addEventListener(
      'DOMContentLoaded',
      () => {
        syncAll(true);
        scheduleCardFlatten(240, [650, 1400], true);
        scheduleInfoPanelSync(240, [550, 1000]);
        ensureMessengerThreadListObserver();
        scheduleUnreadSync(500);
        scheduleMessengerDomNotifyCheck(1200);
        scheduleMessengerArchiveRetries([600, 1600, 3200, 5500], true);
        updateOnlineStatusUi();
        attachBodyObserver();
      },
      { once: true }
    );
  } else {
    syncAll(true);
    scheduleCardFlatten(240, [650, 1400], true);
    scheduleInfoPanelSync(240, [550, 1000]);
    ensureMessengerThreadListObserver();
    scheduleUnreadSync(500);
    scheduleMessengerDomNotifyCheck(1200);
    scheduleMessengerArchiveRetries([600, 1600, 3200, 5500], true);
    updateOnlineStatusUi();
    attachBodyObserver();
  }

  // ---------------------------------------------------------------------------
  // PA 3+ Hybrid Local Archive: Event-Driven Passive Capture & Backfill (0-idle-CPU)
  // ZERO MutationObserver({ subtree: true }) on message grid and ZERO setInterval.
  // ---------------------------------------------------------------------------
  const ARCHIVE_SESSION_CACHE_MAX = 2000;
  const ARCHIVE_MAX_BATCH = 150;
  const ARCHIVE_MAX_BODY_CHARS = 16000;
  const ARCHIVE_MAX_BLOB_BYTES = 8 * 1024 * 1024;
  const ARCHIVE_SCROLL_THROTTLE_MS = 400;

  const MSG_ARCHIVE_RECALLED_RE =
    /(?:tin\s+nhắn\s+(?:đã\s+được\s+thu\s+hồi|này\s+đã\s+bị\s+xóa)|đã\s+thu\s+hồi\s+(?:một\s+)?tin\s+nhắn|unsent\s+a\s+message|removed\s+a\s+message|this\s+message\s+was\s+(?:unsent|deleted))/i;
  const MSG_ARCHIVE_DATE_LINE_RE =
    /^(?:hôm\s+nay|hôm\s+qua|today|yesterday|t[2-7]|cn|thứ\s+[2-7]|chủ\s+nhật|mon|tue|wed|thu|fri|sat|sun|\d{1,2}[:.]\d{2}|\d{1,2}[\/.-]\d{1,2}(?:[\/.-]\d{2,4})?|\d{1,2}\s+(?:tháng|thg)\s+\d{1,2}|(?:jan|feb|mar|apr|may|jun|jul|aug|sep|sept|oct|nov|dec)[a-z]*\s+\d{1,2})/i;
  const MSG_ARCHIVE_TIME_ONLY_RE = /^\d{1,2}:\d{2}(?:\s*(?:am|pm|sa|ch))?$/i;
  const MSG_ARCHIVE_STATUS_NOISE_RE =
    /^(?:đã\s+(?:gửi|nhận|xem)|đang\s+gửi|chưa\s+gửi|enter|bạn\s+đã\s+gửi|you\s+sent|sent|delivered|seen|sending|reply|trả\s+lời|chuyển\s+tiếp|forward|react|bày\s+tỏ\s+cảm\s+xúc|xem\s+thêm|more)$/i;
  const MSG_ARCHIVE_SR_PREFIX_RE =
    /^(?:bạn\s+đã\s+gửi(?:\s+\d+\s+(?:ảnh|hình\s+ảnh|tệp|video|file))?|you\s+sent(?:\s+\d+\s+(?:photos?|images?|attachments?|videos?|files?))?)$/i;
  const MSG_ARCHIVE_ACTION_BTN_LABEL_RE =
    /(?:trả\s*lời|reply|bày\s*tỏ\s*cảm\s*xúc|react|reaction|cảm\s*xúc|xem\s*thêm|more|chuyển\s*tiếp|forward|gỡ|thu\s*hồi|remove|delete|unsend|sao\s*chép|copy|ghim|pin|tải\s*xuống|download|chia\s*sẻ|share)/i;
  const MSG_E2EE_PIN_PROMPT_RE =
    /(?:nhập\s+mã\s*pin|enter\s+(?:your\s+)?pin|khôi\s*phục\s+(?:lịch\s*sử|tin\s*nhắn)|restore\s+(?:chat|message)\s+history|bộ\s*nhớ\s*an\s*toàn)/i;

  const MSG_ARCHIVE_HINT_PILL_ID = 'chathub-archive-hint-pill';
  const MSG_BACKFILL_PILL_ID = 'chathub-backfill-pill';

  let archiveMediaEnabled = true;
  let archiveExcludedKeys = new Set();
  const archiveSessionCache = new Map();
  const archiveBlobSentSet = new Set();
  let archiveCaptureTimer = null;
  let archiveCaptureDueAt = 0;
  let archiveRetryTimer = null;
  let archiveRetryGen = 0;
  let archiveLastScrollTs = 0;
  let lastReportedActiveThreadKey = '';
  let lastReportedActiveThreadTitle = '';

  let messengerThreadArchiveHint = null;
  let lastDomStatsByThread = { threadId: '', visibleCount: 0, oldestMs: null };

  let backfillRunning = false;
  let backfillSessionToken = 0;
  let backfillTimer = null;
  let backfillThreadId = '';
  let backfillCutoffMs = 0;
  let backfillScanned = 0;
  let backfillAdded = 0;
  let backfillStagnantSteps = 0;
  let backfillLastScrollHeight = 0;
  let backfillLastOldestSig = '';
  let backfillStepCount = 0;

  function setArchiveCacheEntry(key, sig) {
    if (archiveSessionCache.size >= ARCHIVE_SESSION_CACHE_MAX && !archiveSessionCache.has(key)) {
      const oldest = archiveSessionCache.keys().next().value;
      if (oldest !== undefined) archiveSessionCache.delete(oldest);
    }
    archiveSessionCache.set(key, sig);
  }

  window.__chathubSetArchiveConfig = (cfg) => {
    if (!cfg || typeof cfg !== 'object') return;
    if (typeof cfg.mediaEnabled === 'boolean') {
      archiveMediaEnabled = cfg.mediaEnabled;
    }
    if (Array.isArray(cfg.excludedThreadKeys)) {
      archiveExcludedKeys = new Set(
        cfg.excludedThreadKeys
          .filter((k) => typeof k === 'string' && k.trim())
          .map((k) => normalizeThreadPath(k))
      );
    }
  };

  function isMessengerStandaloneDateText(raw) {
    const txt = String(raw || '').replace(/\s+/g, ' ').trim();
    if (!txt || txt.length > 48) return false;
    if (MSG_ARCHIVE_TIME_ONLY_RE.test(txt)) return true;
    if (!MSG_ARCHIVE_DATE_LINE_RE.test(txt)) return false;
    const stripped = txt
      .replace(
        /(?:hôm\s+nay|hôm\s+qua|today|yesterday|thứ\s+(?:hai|ba|tư|năm|sáu|bảy|[2-7])|th\s+[2-7]|chủ\s+nhật|t[2-7]|cn|lúc|at|tháng|thg|năm|jan(?:uary)?|feb(?:ruary)?|mar(?:ch)?|apr(?:il)?|may|jun(?:e)?|jul(?:y)?|aug(?:ust)?|sep(?:t|tember)?|oct(?:ober)?|nov(?:ember)?|dec(?:ember)?|mon(?:day)?|tue(?:sday)?|wed(?:nesday)?|thu(?:rsday)?|fri(?:day)?|sat(?:urday)?|sun(?:day)?|am|pm|sa|ch)/gi,
        ''
      )
      .replace(/[\d\/.:,\-\s·•]+/g, '');
    return stripped.length === 0;
  }

  function findMessengerMessageContainer() {
    const mainEl = findBestMessengerMainEl();
    if (!mainEl || !mainEl.isConnected) return null;

    const grids = mainEl.querySelectorAll(
      '[role="grid"], [role="log"], [role="list"], [data-scope="messages_table"]'
    );
    let best = null;
    let bestArea = 0;
    for (let i = 0; i < grids.length; i += 1) {
      const g = grids[i];
      if (g.closest('[role="complementary"], [role="navigation"]')) continue;
      const r = g.getBoundingClientRect();
      if (r.width < 200 || r.height < 120) continue;
      const area = r.width * r.height;
      if (area > bestArea) {
        bestArea = area;
        best = g;
      }
    }
    if (best) return best;
    const scroller = findMessengerMessageScroller(mainEl);
    return scroller || mainEl;
  }

  function collectMessengerMessageRows(container) {
    if (!container) return [];
    const dedupNested = (nodeList) => {
      const out = [];
      for (let i = 0; i < nodeList.length; i += 1) {
        const el = nodeList[i];
        if (!el || !el.isConnected) continue;
        if (el.closest('[role="complementary"], [role="navigation"]')) continue;
        let nested = false;
        for (let k = out.length - 1; k >= Math.max(0, out.length - 10); k -= 1) {
          if (out[k].contains(el)) {
            nested = true;
            break;
          }
        }
        if (!nested) out.push(el);
      }
      return out;
    };

    const primary = dedupNested(container.querySelectorAll('[role="row"]'));
    if (primary.length > 0) return primary;

    const fallback = dedupNested(
      container.querySelectorAll('[role="listitem"], [data-mid], [data-message-id], [id^="mid."]')
    );
    if (fallback.length > 0) return fallback;

    let stack = container;
    for (let depth = 0; depth < 5; depth += 1) {
      const visibleKids = [];
      for (let i = 0; i < stack.children.length; i += 1) {
        const c = stack.children[i];
        if (c.closest('[role="complementary"], [role="navigation"]')) continue;
        const r = c.getBoundingClientRect();
        if (r.width > 0 && r.height > 0) visibleKids.push(c);
      }
      if (visibleKids.length >= 2) {
        return visibleKids;
      }
      if (visibleKids.length === 1) {
        stack = visibleKids[0];
      } else {
        break;
      }
    }
    return [];
  }

  function isMessengerActionButton(btnEl) {
    if (!btnEl) return false;
    if (btnEl.closest('[role="toolbar"]')) return true;
    const lbl = `${btnEl.getAttribute('aria-label') || ''} ${btnEl.getAttribute('title') || ''}`.trim();
    const r = btnEl.getBoundingClientRect();
    const isSmall = r.width > 0 && r.width <= 96 && r.height > 0 && r.height <= 40;
    if (lbl && MSG_ARCHIVE_ACTION_BTN_LABEL_RE.test(lbl) && isSmall) {
      return true;
    }
    if (isSmall && btnEl.querySelector('svg')) {
      return true;
    }
    return false;
  }

  function isVisuallyHiddenNode(el, stopAt) {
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
      if (depth === 0 && (r.width <= 2 || r.height <= 2)) {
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

  function extractMessengerRowText(row, currentDateHeader, currentTimeLabel, senderHint, senderEl) {
    const textParts = [];
    const keptNodes = [];
    let bubbleRect = null;

    // Tier 1: semantic directional & Lexical text nodes
    const candidates = row.querySelectorAll(
      '[dir="auto"], [dir="ltr"], [dir="rtl"], [data-lexical-text="true"]'
    );
    for (let j = 0; j < candidates.length; j += 1) {
      const node = candidates[j];
      if (!node || !node.isConnected) continue;
      if (senderEl && (node === senderEl || senderEl.contains(node))) continue;
      if (node.closest('svg, time, [role="toolbar"], [role="complementary"], [role="navigation"]')) {
        continue;
      }
      if (keptNodes.some((k) => k.contains(node))) continue;
      const btnEl = node.closest('button, [role="button"], [role="toolbar"]');
      if (btnEl && row.contains(btnEl) && isMessengerActionButton(btnEl)) {
        continue;
      }
      if (isVisuallyHiddenNode(node, row)) continue;
      const headingEl = node.closest('h4, h5, [role="heading"]');
      const txt = (node.innerText || node.textContent || '').trim();
      if (!txt || MSG_ARCHIVE_STATUS_NOISE_RE.test(txt) || MSG_ARCHIVE_SR_PREFIX_RE.test(txt)) {
        continue;
      }
      if (txt === currentDateHeader || txt === currentTimeLabel) continue;
      if (headingEl && (isMessengerStandaloneDateText(txt) || (senderHint && txt === senderHint))) {
        continue;
      }
      keptNodes.push(node);
      if (!bubbleRect) {
        bubbleRect = node.getBoundingClientRect();
      }
      if (textParts.length === 0 || textParts[textParts.length - 1] !== txt) {
        textParts.push(txt);
      }
    }

    // Tier 2: TreeWalker fallback for text not wrapped in [dir="auto"]/Lexical spans
    if (textParts.length === 0) {
      const walker = document.createTreeWalker(row, NodeFilter.SHOW_TEXT);
      let tNode = walker.nextNode();
      let visited = 0;
      while (tNode && visited < 120) {
        visited += 1;
        const parent = tNode.parentElement;
        if (
          parent &&
          !(senderEl && (parent === senderEl || senderEl.contains(parent))) &&
          !parent.closest(
            'svg, time, script, style, [role="toolbar"], [role="complementary"], [role="navigation"]'
          )
        ) {
          const btnEl = parent.closest('button, [role="button"], [role="toolbar"]');
          const skipBtn = Boolean(btnEl && row.contains(btnEl) && isMessengerActionButton(btnEl));
          if (!skipBtn && !isVisuallyHiddenNode(parent, row)) {
            const headingEl = parent.closest('h4, h5, [role="heading"]');
            const txt = (tNode.nodeValue || '').replace(/\s+/g, ' ').trim();
            const isDateOrSenderHeading =
              headingEl && (isMessengerStandaloneDateText(txt) || (senderHint && txt === senderHint));
            if (
              txt &&
              !isDateOrSenderHeading &&
              !MSG_ARCHIVE_STATUS_NOISE_RE.test(txt) &&
              !MSG_ARCHIVE_SR_PREFIX_RE.test(txt) &&
              !MSG_ARCHIVE_TIME_ONLY_RE.test(txt) &&
              txt !== currentDateHeader &&
              txt !== currentTimeLabel
            ) {
              if (!bubbleRect) {
                bubbleRect = parent.getBoundingClientRect();
              }
              if (textParts.length === 0 || textParts[textParts.length - 1] !== txt) {
                textParts.push(txt);
              }
            }
          }
        }
        tNode = walker.nextNode();
      }
    }

    // Tier 3: emoji-only bubble (<img alt="👍"> <= 28x28)
    if (textParts.length === 0) {
      const imgs = row.querySelectorAll('img[alt]');
      const emojiChars = [];
      for (let i = 0; i < imgs.length; i += 1) {
        const img = imgs[i];
        if (img.closest('[role="toolbar"], [role="complementary"], [role="navigation"]')) continue;
        const btnEl = img.closest('button, [role="button"]');
        if (btnEl && row.contains(btnEl) && isMessengerActionButton(btnEl)) continue;
        const r = img.getBoundingClientRect();
        if (r.width <= 0 || r.height <= 0 || r.width > 28 || r.height > 28) continue;
        const alt = (img.getAttribute('alt') || '').trim();
        if (alt && alt.length <= 8 && !MSG_ARCHIVE_STATUS_NOISE_RE.test(alt)) {
          emojiChars.push(alt);
          if (!bubbleRect) bubbleRect = r;
        }
      }
      if (emojiChars.length > 0) {
        textParts.push(emojiChars.join(''));
      }
    }

    return { body: textParts.join('\n').trim(), bubbleRect };
  }

  function applyMessengerDateHeader(rawText, state) {
    const txt = String(rawText || '').replace(/\s+/g, ' ').trim();
    if (!isMessengerStandaloneDateText(txt)) return false;
    if (MSG_ARCHIVE_TIME_ONLY_RE.test(txt)) {
      state.currentTimeLabel = txt;
    } else {
      if (state.currentDateHeader !== txt) {
        state.currentDateHeader = txt;
        state.currentTimeLabel = '';
      }
      const rough = parseRoughDateHeaderMs(txt);
      if (rough !== null && (state.oldestDateMs === null || rough < state.oldestDateMs)) {
        state.oldestDateMs = rough;
      }
    }
    return true;
  }

  function reportMessengerActiveThreadIfChanged(force) {
    if (!isChatPath(window.location.pathname)) {
      if (lastReportedActiveThreadKey) {
        lastReportedActiveThreadKey = '';
        lastReportedActiveThreadTitle = '';
        messengerThreadArchiveHint = null;
        hideMessengerArchiveHintPill();
      }
      return;
    }
    const meta = getActiveMessengerThreadMeta();
    const id = meta.id || '';
    const title = meta.title || '';
    if (!id) return;
    if (
      force ||
      id !== lastReportedActiveThreadKey ||
      (title && title !== lastReportedActiveThreadTitle)
    ) {
      const idChanged = id !== lastReportedActiveThreadKey;
      lastReportedActiveThreadKey = id;
      lastReportedActiveThreadTitle = title;
      if (idChanged) {
        messengerThreadArchiveHint = null;
        hideMessengerArchiveHintPill();
      }
      sendIpc({
        action: 'active_thread_changed',
        thread_id: id,
        thread_title: title,
      });
    }
  }

  function hideMessengerArchiveHintPill() {
    const el = document.getElementById(MSG_ARCHIVE_HINT_PILL_ID);
    if (el) el.style.display = 'none';
  }

  function updateMessengerArchiveHintPill() {
    if (!isChatPath(window.location.pathname) || backfillRunning || hasMessengerFullscreenOverlay()) {
      hideMessengerArchiveHintPill();
      return;
    }
    const hint = messengerThreadArchiveHint;
    if (!hint || !hint.threadId || !(hint.totalCount > 0)) {
      hideMessengerArchiveHintPill();
      return;
    }
    const meta = getActiveMessengerThreadMeta();
    if (!meta.id || normalizeThreadPath(meta.id) !== normalizeThreadPath(hint.threadId)) {
      hideMessengerArchiveHintPill();
      return;
    }
    const container = findMessengerMessageContainer();
    const scroller = findMessengerMessageScroller(container);
    if (!scroller || scroller.scrollTop > 48) {
      hideMessengerArchiveHintPill();
      return;
    }
    const domSame = lastDomStatsByThread.threadId === meta.id;
    const visibleCount = domSame ? lastDomStatsByThread.visibleCount : 0;
    const domOldestMs = domSame ? lastDomStatsByThread.oldestMs : null;
    const hasOlderOnDisk =
      hint.totalCount > visibleCount ||
      (typeof hint.oldestMs === 'number' &&
        typeof domOldestMs === 'number' &&
        hint.oldestMs < domOldestMs - 60000);
    if (!hasOlderOnDisk) {
      hideMessengerArchiveHintPill();
      return;
    }

    const sRect = scroller.getBoundingClientRect();
    if (sRect.width < 200 || sRect.height < 120) {
      hideMessengerArchiveHintPill();
      return;
    }

    let pill = document.getElementById(MSG_ARCHIVE_HINT_PILL_ID);
    if (!pill) {
      pill = document.createElement('button');
      pill.id = MSG_ARCHIVE_HINT_PILL_ID;
      pill.type = 'button';
      pill.addEventListener(
        'click',
        (e) => {
          e.preventDefault();
          e.stopPropagation();
          e.stopImmediatePropagation();
          const curMeta = getActiveMessengerThreadMeta();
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
      messengerThreadArchiveHint = null;
      hideMessengerArchiveHintPill();
      return;
    }
    messengerThreadArchiveHint = {
      threadId: typeof hint.threadId === 'string' ? normalizeThreadPath(hint.threadId) : '',
      totalCount: Number(hint.totalCount) || 0,
      oldestMs: typeof hint.oldestMs === 'number' ? hint.oldestMs : null,
    };
    updateMessengerArchiveHintPill();
  };

  function updateMessengerBackfillPill() {
    let pill = document.getElementById(MSG_BACKFILL_PILL_ID);
    if (!backfillRunning) {
      if (pill) pill.remove();
      return;
    }
    if (hasMessengerFullscreenOverlay()) {
      if (pill) pill.style.display = 'none';
      return;
    }
    const container = findMessengerMessageContainer();
    const scroller = findMessengerMessageScroller(container);
    const sRect = scroller ? scroller.getBoundingClientRect() : null;
    const topPx = sRect ? Math.round(Math.max(10, sRect.top + 10)) : 56;
    const dark = window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches;

    if (!pill) {
      pill = document.createElement('div');
      pill.id = MSG_BACKFILL_PILL_ID;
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
          stopMessengerBackfill('stopped');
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
      labelEl.textContent = `Đang kéo tin cũ: +${backfillAdded} tin`;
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

  function findMessengerMessageScroller(container) {
    if (!container) return null;
    let cur = container;
    for (let depth = 0; cur && cur !== document.body && depth < 6; depth += 1) {
      if (cur.scrollHeight > cur.clientHeight + 24 && cur.clientHeight >= 160) {
        const oy = window.getComputedStyle(cur).overflowY;
        if (oy === 'auto' || oy === 'scroll' || oy === 'overlay') {
          return cur;
        }
      }
      cur = cur.parentElement;
    }
    const divs = container.querySelectorAll('div');
    const limit = Math.min(divs.length, 90);
    let best = null;
    let bestH = 0;
    for (let i = 0; i < limit; i += 1) {
      const el = divs[i];
      if (el.closest('[role="complementary"], [role="navigation"]')) continue;
      if (el.scrollHeight > el.clientHeight + 24 && el.clientHeight >= 180) {
        const oy = window.getComputedStyle(el).overflowY;
        if ((oy === 'auto' || oy === 'scroll' || oy === 'overlay') && el.clientHeight > bestH) {
          bestH = el.clientHeight;
          best = el;
        }
      }
    }
    return best;
  }

  function isMessengerE2eePinBannerVisible() {
    const mainEl =
      (patchedMainEl && patchedMainEl.isConnected && patchedMainEl) ||
      document.querySelector('div[role="main"]');
    const scopes = mainEl ? [mainEl, document.body] : [document.body];
    for (let s = 0; s < scopes.length; s += 1) {
      const root = scopes[s];
      if (!root) continue;
      const banners = root.querySelectorAll(
        '[role="banner"], [role="alert"], [role="dialog"], [role="status"], button, a[href*="secure_storage"], a[href*="encrypted_backups"], a[href*="messenger_e2ee"]'
      );
      const limit = Math.min(banners.length, 60);
      for (let i = 0; i < limit; i += 1) {
        const el = banners[i];
        const r = el.getBoundingClientRect();
        if (r.width < 20 || r.height < 16) continue;
        const txt = (el.textContent || '').replace(/\s+/g, ' ').trim();
        if (txt.length > 4 && txt.length <= 260 && MSG_E2EE_PIN_PROMPT_RE.test(txt)) {
          return true;
        }
      }
    }
    return false;
  }

  function parseRoughDateHeaderMs(raw) {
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
    m = /(\d{1,2})\s+(?:thang|thg)\s+(\d{1,2})(?:[,\s]+(?:nam\s+)?(\d{4}))?/.exec(s);
    if (m) {
      const d = Number(m[1]);
      const mo = Number(m[2]);
      let y = m[3] ? Number(m[3]) : now.getFullYear();
      let dt = new Date(y, mo - 1, d);
      if (!m[3] && dt.getTime() > Date.now() + 86400000) {
        dt = new Date(y - 1, mo - 1, d);
      }
      return dt.getTime();
    }
    const enMonths = {
      jan: 0, feb: 1, mar: 2, apr: 3, may: 4, jun: 5,
      jul: 6, aug: 7, sep: 8, sept: 8, oct: 9, nov: 10, dec: 11,
    };
    m = /(jan|feb|mar|apr|may|jun|jul|aug|sep|sept|oct|nov|dec)[a-z]*\s+(\d{1,2})(?:[,\s]+(\d{4}))?/.exec(s);
    if (m && enMonths[m[1]] !== undefined) {
      const mo = enMonths[m[1]];
      const d = Number(m[2]);
      let y = m[3] ? Number(m[3]) : now.getFullYear();
      let dt = new Date(y, mo, d);
      if (!m[3] && dt.getTime() > Date.now() + 86400000) {
        dt = new Date(y - 1, mo, d);
      }
      return dt.getTime();
    }
    return null;
  }

  function extractMessengerRowImage(row, container) {
    if (!archiveMediaEnabled) return null;
    const imgs = row.querySelectorAll('img');
    for (let i = 0; i < imgs.length; i += 1) {
      const img = imgs[i];
      const rect = img.getBoundingClientRect();
      if (rect.width < 70 || rect.height < 70) continue;
      if (img.complete && (img.naturalWidth < 50 || img.naturalHeight < 50)) continue;
      if (isCircularAvatarImage(img, rect)) continue;
      const src = pickBestImageSrc(img);
      if (!src || MSG_STICKER_HINT_RE.test(src)) continue;
      let stickerEl = img;
      let isSticker = false;
      for (let d = 0; stickerEl && d < 4 && stickerEl !== container; d += 1) {
        const lbl = `${stickerEl.getAttribute('aria-label') || ''} ${stickerEl.getAttribute('alt') || ''}`;
        if (MSG_STICKER_LABEL_RE.test(lbl)) {
          isSticker = true;
          break;
        }
        stickerEl = stickerEl.parentElement;
      }
      if (isSticker) continue;
      if (hasVideoThumbnailCues(img, rect)) continue;
      if (src.startsWith('https://') && isAllowedMessengerPreviewUrl(src)) {
        return { kind: 'url', value: src };
      }
      if ((src.startsWith('blob:') || src.startsWith('data:image/')) && !/^data:image\/svg/i.test(src)) {
        return { kind: 'blob', value: src };
      }
    }
    return null;
  }

  function enqueueMessengerBlobArchive(blobUrl, meta, msgPayload) {
    if (archiveBlobSentSet.has(blobUrl)) return;
    if (archiveBlobSentSet.size > 400) {
      archiveBlobSentSet.clear();
    }
    archiveBlobSentSet.add(blobUrl);

    const dispatchBase64 = (b64) => {
      if (!b64 || b64.length * 0.75 > ARCHIVE_MAX_BLOB_BYTES) return;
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
        if (!blob || blob.size <= 0 || blob.size > ARCHIVE_MAX_BLOB_BYTES) return;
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

  function captureMessengerVisibleMessages(isBackfill) {
    if (!isChatPath(window.location.pathname)) {
      return { sent: 0, cachedCount: 0, totalRows: 0, oldestDateMs: null, oldestSig: '' };
    }
    const meta = getActiveMessengerThreadMeta();
    if (meta.id) {
      reportMessengerActiveThreadIfChanged(false);
    }
    if (!meta.id || archiveExcludedKeys.has(meta.id)) {
      return { sent: 0, cachedCount: 0, totalRows: 0, oldestDateMs: null, oldestSig: '' };
    }
    const container = findMessengerMessageContainer();
    if (!container) {
      return { sent: 0, cachedCount: 0, totalRows: 0, oldestDateMs: null, oldestSig: '' };
    }

    const gridRect = container.getBoundingClientRect();
    const gridMidX = gridRect.left + gridRect.width * 0.5;
    const rows = collectMessengerMessageRows(container);
    if (rows.length === 0) {
      return { sent: 0, cachedCount: 0, totalRows: 0, oldestDateMs: null, oldestSig: '' };
    }

    const dateState = {
      currentDateHeader: '',
      currentTimeLabel: '',
      oldestDateMs: null,
    };
    let lastIncomingSender = meta.title || 'Messenger';
    let oldestSig = '';
    let blobsScheduled = 0;
    let cachedCount = 0;
    let extractedMessagesCount = 0;
    const bucketCounts = new Map();
    const batch = [];

    const maxSlice = 260;
    let startIdx = 0;
    let endIdx = rows.length;
    if (rows.length > maxSlice) {
      if (isBackfill) {
        startIdx = 0;
        endIdx = maxSlice;
      } else {
        startIdx = rows.length - maxSlice;
        endIdx = rows.length;
        // Seed currentDateHeader/currentTimeLabel from up to 20 rows preceding the tail slice.
        const seedFrom = Math.max(0, startIdx - 20);
        for (let s = seedFrom; s < startIdx; s += 1) {
          const seedRow = rows[s];
          if (!seedRow || seedRow.closest('[role="complementary"], [role="navigation"]')) continue;
          const sTxt = (seedRow.textContent || '').replace(/\s+/g, ' ').trim();
          if (!applyMessengerDateHeader(sTxt, dateState)) {
            const seedHeadings = seedRow.querySelectorAll('h4, h5, [role="heading"], time');
            for (let h = 0; h < seedHeadings.length; h += 1) {
              applyMessengerDateHeader(seedHeadings[h].textContent || '', dateState);
            }
          }
        }
      }
    }

    for (let i = startIdx; i < endIdx; i += 1) {
      const row = rows[i];
      if (!row || row.closest('[role="complementary"], [role="navigation"]')) continue;
      const rRect = row.getBoundingClientRect();
      if (rRect.height <= 0 || rRect.width <= 0) continue;

      // Check standalone date/time header rows
      const rowText = (row.textContent || '').replace(/\s+/g, ' ').trim();
      const hasMediaImg = Boolean(row.querySelector('img'));

      if (rowText && !hasMediaImg && applyMessengerDateHeader(rowText, dateState)) {
        continue;
      }

      // Some Messenger rows embed a date header heading above a bubble inside the same row
      const headings = row.querySelectorAll('h4, h5, [role="heading"], time');
      for (let h = 0; h < headings.length; h += 1) {
        applyMessengerDateHeader(headings[h].textContent || '', dateState);
      }

      // Peek sender element before text extraction so sender labels aren't merged into body
      let rowSenderEl = null;
      let rowSenderHint = '';
      const senderHeading = row.querySelector('h5');
      if (senderHeading) {
        const sTxt = (senderHeading.textContent || '').replace(/\s+/g, ' ').trim();
        if (
          sTxt &&
          sTxt.length <= 64 &&
          !isMessengerStandaloneDateText(sTxt) &&
          !MSG_ARCHIVE_STATUS_NOISE_RE.test(sTxt) &&
          !MSG_ARCHIVE_SR_PREFIX_RE.test(sTxt)
        ) {
          rowSenderEl = senderHeading;
          rowSenderHint = sTxt;
        }
      }
      if (!rowSenderEl) {
        const tableSenderEl = row.querySelector('[data-scope="messages_table"] span[dir="auto"]');
        if (tableSenderEl) {
          const allDirs = row.querySelectorAll('[dir="auto"], [dir="ltr"], [dir="rtl"]');
          if (allDirs.length >= 2) {
            const firstR = tableSenderEl.getBoundingClientRect();
            const secondEl = allDirs[0] === tableSenderEl ? allDirs[1] : allDirs[0];
            const secondR = secondEl ? secondEl.getBoundingClientRect() : null;
            const sTxt = (tableSenderEl.textContent || '').replace(/\s+/g, ' ').trim();
            if (
              sTxt &&
              sTxt.length <= 64 &&
              firstR.height > 0 &&
              firstR.height <= 24 &&
              secondR &&
              firstR.bottom <= secondR.top + 3 &&
              !isMessengerStandaloneDateText(sTxt) &&
              !MSG_ARCHIVE_STATUS_NOISE_RE.test(sTxt) &&
              !MSG_ARCHIVE_SR_PREFIX_RE.test(sTxt)
            ) {
              rowSenderEl = tableSenderEl;
              rowSenderHint = sTxt;
            }
          }
        }
      }

      const extracted = extractMessengerRowText(
        row,
        dateState.currentDateHeader,
        dateState.currentTimeLabel,
        rowSenderHint,
        rowSenderEl
      );
      let body = extracted.body;
      const bubbleRect = extracted.bubbleRect;
      if (body.length > ARCHIVE_MAX_BODY_CHARS) {
        body = body.slice(0, ARCHIVE_MAX_BODY_CHARS);
      }

      const mediaFound = extractMessengerRowImage(row, container);
      if (!body && !mediaFound) continue;
      extractedMessagesCount += 1;

      const isRecalled = MSG_ARCHIVE_RECALLED_RE.test(body);

      // Determine outgoing vs incoming from hidden prefix or bubble alignment
      let isOutgoing = false;
      if (/^(?:bạn\s+đã\s+gửi|you\s+sent)\b/i.test(rowText)) {
        isOutgoing = true;
      } else {
        const alignRect = bubbleRect || rRect;
        if (alignRect.width > 0 && alignRect.left > gridMidX - 24 && alignRect.right >= gridRect.right - 120) {
          isOutgoing = true;
        }
      }

      let sender = isOutgoing ? 'Bạn' : lastIncomingSender;
      if (!isOutgoing) {
        if (rowSenderHint && rowSenderHint !== body) {
          sender = rowSenderHint;
          lastIncomingSender = rowSenderHint;
        } else {
          const senderEl = row.querySelector('[data-scope="messages_table"] span[dir="auto"]');
          if (senderEl) {
            const sTxt = (senderEl.textContent || '').replace(/\s+/g, ' ').trim();
            if (
              sTxt &&
              sTxt.length <= 64 &&
              sTxt !== body &&
              !isMessengerStandaloneDateText(sTxt) &&
              !MSG_ARCHIVE_STATUS_NOISE_RE.test(sTxt)
            ) {
              sender = sTxt;
              lastIncomingSender = sTxt;
            }
          }
        }
      }

      const midEl = row.querySelector('[data-mid], [data-message-id], [id^="mid."]');
      const platformMsgId =
        row.getAttribute('data-mid') ||
        row.getAttribute('data-message-id') ||
        (row.id && row.id.startsWith('mid.') ? row.id : '') ||
        (midEl && (midEl.getAttribute('data-mid') || midEl.getAttribute('data-message-id') || midEl.id)) ||
        undefined;

      const mediaKey = mediaFound ? mediaFound.value.split('?')[0] : '';
      const bucketKey = `${dateState.currentDateHeader}|${dateState.currentTimeLabel}|${sender}|${body.slice(0, 80)}|${mediaKey}`;
      const bucketSeq = bucketCounts.get(bucketKey) || 0;
      bucketCounts.set(bucketKey, bucketSeq + 1);

      const sessionKey = platformMsgId
        ? `m:${meta.id}:pid:${platformMsgId}`
        : `m:${meta.id}:${bucketKey}:${bucketSeq}`;
      const stateSig = `${body.length}:${isRecalled ? 1 : 0}:${mediaKey}`;

      if (!oldestSig) {
        oldestSig = sessionKey;
      }
      if (archiveSessionCache.get(sessionKey) === stateSig) {
        cachedCount += 1;
        continue;
      }
      const deferredBlob = Boolean(mediaFound && mediaFound.kind === 'blob' && blobsScheduled >= 3);
      if (!deferredBlob) {
        setArchiveCacheEntry(sessionKey, stateSig);
      }

      const msgObj = {
        platform_msg_id: platformMsgId,
        sender,
        is_outgoing: isOutgoing,
        body,
        raw_date_header: dateState.currentDateHeader || undefined,
        raw_time_label: dateState.currentTimeLabel || undefined,
        bucket_seq: bucketSeq,
        media_url: mediaFound && mediaFound.kind === 'url' ? mediaFound.value : undefined,
        is_recalled: isRecalled,
      };

      if (mediaFound && mediaFound.kind === 'blob' && blobsScheduled < 3) {
        blobsScheduled += 1;
        enqueueMessengerBlobArchive(mediaFound.value, meta, {
          is_backfill: isBackfill,
          msg: msgObj,
        });
      }

      batch.push(msgObj);
    }

    lastDomStatsByThread = {
      threadId: meta.id,
      visibleCount: extractedMessagesCount,
      oldestMs: dateState.oldestDateMs,
    };

    if (batch.length > 0) {
      const capturedAt = Date.now();
      const tzMins = -new Date().getTimezoneOffset();
      for (let off = 0; off < batch.length; off += ARCHIVE_MAX_BATCH) {
        sendIpc({
          action: 'archive_messages_batch',
          thread_id: meta.id,
          thread_title: meta.title,
          is_backfill: Boolean(isBackfill),
          captured_at_ms: capturedAt,
          tz_offset_mins: tzMins,
          messages: batch.slice(off, off + ARCHIVE_MAX_BATCH),
        });
      }
    }

    updateMessengerArchiveHintPill();

    return {
      sent: batch.length,
      cachedCount,
      totalRows: rows.length,
      oldestDateMs: dateState.oldestDateMs,
      oldestSig,
    };
  }

  function scheduleMessengerArchiveCapture(delayMs) {
    const wait = Math.max(0, Number(delayMs) || 450);
    const dueAt = performance.now() + wait;
    if (archiveCaptureTimer) {
      if (dueAt >= archiveCaptureDueAt) {
        return;
      }
      clearTimeout(archiveCaptureTimer);
      archiveCaptureTimer = null;
    }
    archiveCaptureDueAt = dueAt;
    archiveCaptureTimer = setTimeout(() => {
      archiveCaptureTimer = null;
      archiveCaptureDueAt = 0;
      captureMessengerVisibleMessages(false);
    }, wait);
  }

  function scheduleMessengerArchiveRetries(offsetsMs, isStartup) {
    if (archiveRetryTimer) {
      clearTimeout(archiveRetryTimer);
      archiveRetryTimer = null;
    }
    const list = Array.isArray(offsetsMs) ? offsetsMs : [600, 1600, 3200, 5500];
    if (list.length === 0) return;
    archiveRetryGen += 1;
    const gen = archiveRetryGen;
    let idx = 0;
    let prevOffset = 0;

    const runNext = () => {
      if (gen !== archiveRetryGen || idx >= list.length) return;
      const stepIdx = idx;
      const targetOffset = Math.max(prevOffset, Number(list[idx]) || 0);
      const stepDelay = Math.max(0, targetOffset - prevOffset);
      prevOffset = targetOffset;
      idx += 1;
      archiveRetryTimer = setTimeout(() => {
        archiveRetryTimer = null;
        if (gen !== archiveRetryGen) return;

        // On the very first startup tick, defer if the sidebar hasn't mounted thread links yet
        // and we only have a fallback `title:*` key so the next tick resolves the canonical path.
        if (isStartup && stepIdx === 0) {
          const meta = getActiveMessengerThreadMeta();
          if (meta.id && meta.id.startsWith('title:') && queryMessengerThreadLinks().length === 0) {
            runNext();
            return;
          }
        }

        const res = captureMessengerVisibleMessages(false);
        reportMessengerActiveThreadIfChanged(false);
        // Never early-exit on the first 2 startup checkpoints so late-hydrated E2EE bubbles are caught.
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
    if (archiveCaptureTimer) {
      clearTimeout(archiveCaptureTimer);
      archiveCaptureTimer = null;
      archiveCaptureDueAt = 0;
    }
    const res = captureMessengerVisibleMessages(false);
    reportMessengerActiveThreadIfChanged(true);
    return res;
  };

  function onMessengerArchiveThreadChange() {
    if (backfillRunning) {
      const meta = getActiveMessengerThreadMeta();
      if (!meta.id || meta.id !== backfillThreadId) {
        stopMessengerBackfill('thread_changed');
      }
    }
    reportMessengerActiveThreadIfChanged(true);
    scheduleMessengerArchiveRetries([350, 1100, 2400]);
  }

  document.addEventListener(
    'scroll',
    (event) => {
      if (!isChatPath(window.location.pathname)) return;
      const target = event.target;
      if (!(target instanceof Element)) return;
      const mainEl = findBestMessengerMainEl();
      if (!mainEl || !mainEl.contains(target)) return;
      if (target.closest('[role="complementary"], [role="navigation"]')) return;
      updateMessengerArchiveHintPill();
      const now = performance.now();
      if (now - archiveLastScrollTs < ARCHIVE_SCROLL_THROTTLE_MS) return;
      archiveLastScrollTs = now;
      scheduleMessengerArchiveCapture(260);
    },
    { capture: true, passive: true }
  );

  function stopMessengerBackfill(reason) {
    const wasRunning = backfillRunning;
    backfillSessionToken += 1;
    backfillRunning = false;
    if (backfillTimer) {
      clearTimeout(backfillTimer);
      backfillTimer = null;
    }
    updateMessengerBackfillPill();
    updateMessengerArchiveHintPill();
    if (wasRunning) {
      sendIpc({
        action: 'archive_backfill_status',
        thread_id: backfillThreadId,
        added: backfillAdded,
        scanned: backfillScanned,
        done: true,
        reason: reason || 'stopped',
      });
    }
  }

  window.__chathubStopBackfill = () => {
    stopMessengerBackfill('stopped');
  };

  window.__chathubStartBackfill = (scope) => {
    stopMessengerBackfill('stopped');
    const meta = getActiveMessengerThreadMeta();
    const container = findMessengerMessageContainer();
    const scroller = findMessengerMessageScroller(container);

    if (!meta.id || !scroller) {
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

    if (isMessengerE2eePinBannerVisible()) {
      sendIpc({
        action: 'archive_backfill_status',
        thread_id: meta.id,
        added: 0,
        scanned: 0,
        done: true,
        reason: 'e2ee_pin_required',
      });
      return;
    }

    backfillSessionToken += 1;
    const token = backfillSessionToken;
    backfillRunning = true;
    backfillThreadId = meta.id;
    backfillScanned = 0;
    backfillAdded = 0;
    backfillStagnantSteps = 0;
    backfillLastScrollHeight = scroller.scrollHeight;
    backfillLastOldestSig = '';
    backfillStepCount = 0;
    hideMessengerArchiveHintPill();
    updateMessengerBackfillPill();

    const nowMs = Date.now();
    if (scope === '3m') {
      backfillCutoffMs = nowMs - 90 * 86400 * 1000;
    } else if (scope === '1y') {
      backfillCutoffMs = nowMs - 365 * 86400 * 1000;
    } else {
      backfillCutoffMs = 0;
    }

    const runStep = () => {
      if (!backfillRunning || token !== backfillSessionToken) return;
      const curMeta = getActiveMessengerThreadMeta();
      if (!curMeta.id || curMeta.id !== backfillThreadId) {
        stopMessengerBackfill('thread_changed');
        return;
      }
      if (isMessengerE2eePinBannerVisible()) {
        stopMessengerBackfill('e2ee_pin_required');
        return;
      }

      const curContainer = findMessengerMessageContainer();
      const curScroller = findMessengerMessageScroller(curContainer);
      if (!curScroller) {
        stopMessengerBackfill('not_in_chat');
        return;
      }

      const res = captureMessengerVisibleMessages(true);
      backfillScanned += 1;
      backfillAdded += res.sent;
      backfillStepCount += 1;
      updateMessengerBackfillPill();

      if (backfillCutoffMs > 0 && res.oldestDateMs !== null && res.oldestDateMs <= backfillCutoffMs) {
        stopMessengerBackfill('reached_cutoff');
        return;
      }

      const curHeight = curScroller.scrollHeight;
      const unchanged =
        curScroller.scrollTop <= 12 &&
        curHeight === backfillLastScrollHeight &&
        res.oldestSig === backfillLastOldestSig &&
        res.sent === 0;
      if (unchanged) {
        backfillStagnantSteps += 1;
      } else {
        backfillStagnantSteps = 0;
      }
      backfillLastScrollHeight = curHeight;
      backfillLastOldestSig = res.oldestSig;

      if (backfillStagnantSteps >= 5 || backfillStepCount >= 2500) {
        stopMessengerBackfill('reached_top');
        return;
      }

      if (backfillStepCount === 1 || backfillStepCount % 2 === 0 || res.sent > 0) {
        sendIpc({
          action: 'archive_backfill_status',
          thread_id: backfillThreadId,
          added: backfillAdded,
          scanned: backfillScanned,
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
      backfillTimer = setTimeout(runStep, jitterMs);
    };

    runStep();
  };

  if (document.documentElement) {
    const docObserver = new MutationObserver(() => {
      if (!isLayoutHealthy()) {
        scheduleSync(false);
      }
    });
    docObserver.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ['class'],
      childList: true,
      subtree: false,
    });
  }
})();
