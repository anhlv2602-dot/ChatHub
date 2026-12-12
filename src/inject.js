(() => {
  'use strict';

  const IPC_TOKEN = '__IPC_TOKEN__';
  const MESSENGER_URL = 'https://www.facebook.com/messages/';
  const ALLOWED_PATH_RE = /^\/(messages|t|e2ee|messenger_media|groupcall|videocall|call|login(\.php)?|checkpoint|two_step_verification|two_factor|recover|auth|privacy\/consent|cookie|consent)(\/|$)/i;
  const CHAT_PATH_RE = /^\/(messages|t|e2ee)(\/|$)/i;

  function isRedirectShimHost(hostname) {
    const host = (hostname || '').toLowerCase();
    return host === 'l.facebook.com' || host === 'lm.facebook.com';
  }

  function isTrustedMetaHost(hostname) {
    const host = (hostname || '').toLowerCase();
    if (isRedirectShimHost(host)) return false;
    return (
      host === 'facebook.com' ||
      host.endsWith('.facebook.com') ||
      host === 'messenger.com' ||
      host.endsWith('.messenger.com')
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
    (window.location.protocol !== 'https:' && window.location.protocol !== 'http:') ||
    !isTrustedMetaHost(window.location.hostname)
  ) {
    return;
  }

  function isChatPath(pathname) {
    return CHAT_PATH_RE.test(pathname || '');
  }

  function isAllowedFacebookTarget(rawHref) {
    try {
      const parsed = new URL(rawHref, window.location.href);
      if (!isTrustedMetaHost(parsed.hostname)) return true;
      if (parsed.hostname.toLowerCase() === 'accountscenter.facebook.com') return true;
      return ALLOWED_PATH_RE.test(parsed.pathname);
    } catch {
      return false;
    }
  }

  function isAllowedInPageUrl(rawUrl) {
    try {
      const parsed = new URL(rawUrl, window.location.href);
      if (!isTrustedMetaHost(parsed.hostname)) return false;
      if (parsed.hostname.toLowerCase() === 'accountscenter.facebook.com') return true;
      return ALLOWED_PATH_RE.test(parsed.pathname);
    } catch {
      return false;
    }
  }

  let lastAllowedChatUrl = isChatPath(window.location.pathname)
    ? window.location.href
    : MESSENGER_URL;

  function injectLockStyle() {
    const STYLE_ID = 'messenger-mac-lock-style';
    if (document.getElementById(STYLE_ID)) return;
    const target = document.head || document.documentElement;
    if (!target) return;

    const style = document.createElement('style');
    style.id = STYLE_ID;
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

      div[role="banner"] {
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

  function stripOuterCardBox(el) {
    const cs = window.getComputedStyle(el);
    const sides = [
      ['paddingTop', 'padding-top'],
      ['paddingRight', 'padding-right'],
      ['paddingBottom', 'padding-bottom'],
      ['paddingLeft', 'padding-left'],
      ['gap', 'gap'],
      ['columnGap', 'column-gap'],
      ['rowGap', 'row-gap'],
    ];
    for (const [prop, cssName] of sides) {
      const val = parseFloat(cs[prop]) || 0;
      if (val >= 4 && val <= 28) {
        el.style.setProperty(cssName, '0px', 'important');
      }
    }

    el.style.setProperty('margin', '0px', 'important');
    el.style.setProperty('border-radius', '0px', 'important');
    el.style.setProperty('border', 'none', 'important');
    el.style.setProperty('box-shadow', 'none', 'important');
    el.style.setProperty('height', '100vh', 'important');
    el.style.setProperty('min-height', '100vh', 'important');
    el.style.setProperty('max-height', '100vh', 'important');
  }

  function hideBannerAndReclaimLayout() {
    injectLockStyle();
    if (!isChatPath(window.location.pathname)) return;

    document.documentElement.style.setProperty('--header-height', '0px', 'important');
    if (document.body) {
      document.body.style.setProperty('--header-height', '0px', 'important');
    }

    const banners = document.querySelectorAll('div[role="banner"]');
    for (const banner of banners) {
      banner.style.setProperty('display', 'none', 'important');
      banner.style.setProperty('height', '0px', 'important');
      banner.style.setProperty('min-height', '0px', 'important');
      banner.style.setProperty('max-height', '0px', 'important');
      banner.style.setProperty('overflow', 'hidden', 'important');
      banner.style.setProperty('visibility', 'hidden', 'important');
      banner.style.setProperty('pointer-events', 'none', 'important');
    }

    if (!document.body) return;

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
      collectShallowBfs(mainEl, 8, seen, skeleton);
    }

    const vw = window.innerWidth;
    const vh = window.innerHeight;

    for (const el of skeleton) {
      let cs = window.getComputedStyle(el);
      const headerVar = cs.getPropertyValue('--header-height').trim();
      if (headerVar && headerVar !== '0px') {
        el.style.setProperty('--header-height', '0px', 'important');
      }

      let rect = el.getBoundingClientRect();
      if (rect.width <= 0 && rect.height <= 0) continue;

      const isTopLevel =
        rect.width >= vw - 20 ||
        mainAncestorsSet.has(el) ||
        el.getAttribute('role') === 'main';

      if (isTopLevel) {
        const padTop = parseFloat(cs.paddingTop) || 0;
        const marginTop = parseFloat(cs.marginTop) || 0;
        const topVal = parseFloat(cs.top) || 0;
        let changedTop = false;

        if (rect.top >= 50 && rect.top <= 62 && topVal >= 50 && topVal <= 62) {
          el.style.setProperty('top', '0px', 'important');
          changedTop = true;
        }
        if (padTop >= 50 && padTop <= 62) {
          el.style.setProperty('padding-top', '0px', 'important');
          changedTop = true;
        }
        if (marginTop >= 50 && marginTop <= 62) {
          el.style.setProperty('margin-top', '0px', 'important');
          changedTop = true;
        }

        if (changedTop) {
          rect = el.getBoundingClientRect();
          cs = window.getComputedStyle(el);
        }
      }

      const T = Math.max(0, Math.round(rect.top));
      const bottomGap = vh - rect.bottom;
      const hPx = parseFloat(cs.height);
      const minHPx = parseFloat(cs.minHeight);
      const maxHPx = parseFloat(cs.maxHeight);

      if (T <= 2) {
        const shortByBanner = rect.height >= vh - 120 && bottomGap >= 48 && bottomGap <= 64;
        const hClamped = near(hPx, vh - 56, 6);
        const minClamped = near(minHPx, vh - 56, 6);
        const maxClamped = near(maxHPx, vh - 56, 6);

        if (shortByBanner || hClamped || minClamped) {
          el.style.setProperty('height', '100vh', 'important');
          el.style.setProperty('min-height', '100vh', 'important');
          el.style.setProperty('max-height', '100vh', 'important');
        } else if (maxClamped) {
          el.style.setProperty('max-height', '100vh', 'important');
        }
      } else if (T > 2 && T <= 32) {
        const expectedGap = T + 56;
        const expectedH = vh - 56 - T * 2;
        const targetExpr = 'calc(100vh - ' + (T * 2) + 'px)';
        const shortByBanner = rect.height >= vh - 140 && Math.abs(bottomGap - expectedGap) <= 8;
        const hClamped = near(hPx, expectedH, 6);
        const minClamped = near(minHPx, expectedH, 6);
        const maxClamped = near(maxHPx, expectedH, 6);

        if (shortByBanner) {
          el.style.setProperty('height', targetExpr, 'important');
          el.style.setProperty('min-height', targetExpr, 'important');
          el.style.setProperty('max-height', targetExpr, 'important');
        } else if (hClamped || minClamped || maxClamped) {
          if (hClamped) el.style.setProperty('height', targetExpr, 'important');
          if (minClamped) el.style.setProperty('min-height', targetExpr, 'important');
          if (maxClamped) el.style.setProperty('max-height', targetExpr, 'important');
        }
      }
    }

    if (mainEl) {
      const initialMainRect = mainEl.getBoundingClientRect();
      let rightPaneRoot = mainEl;
      let splitContainer = mainEl.parentElement;

      while (splitContainer && splitContainer !== document.body && splitContainer !== document.documentElement) {
        const ancRect = splitContainer.getBoundingClientRect();
        const wrapsOnlyRightPane =
          ancRect.left >= initialMainRect.left - 32 &&
          ancRect.width <= initialMainRect.width + 64;
        if (wrapsOnlyRightPane) {
          stripOuterCardBox(splitContainer);
          rightPaneRoot = splitContainer;
          splitContainer = splitContainer.parentElement;
        } else {
          break;
        }
      }

      if (splitContainer && splitContainer !== document.body && splitContainer !== document.documentElement) {
        const pCs = window.getComputedStyle(splitContainer);
        const pt = parseFloat(pCs.paddingTop) || 0;
        const pr = parseFloat(pCs.paddingRight) || 0;
        const pb = parseFloat(pCs.paddingBottom) || 0;
        const pl = parseFloat(pCs.paddingLeft) || 0;
        const gapVal = parseFloat(pCs.gap) || 0;
        const colGapVal = parseFloat(pCs.columnGap) || 0;

        if (pt >= 4 && pt <= 28) splitContainer.style.setProperty('padding-top', '0px', 'important');
        if (pr >= 4 && pr <= 28) splitContainer.style.setProperty('padding-right', '0px', 'important');
        if (pb >= 4 && pb <= 28) splitContainer.style.setProperty('padding-bottom', '0px', 'important');
        if (pl >= 4 && pl <= 28) splitContainer.style.setProperty('padding-left', '0px', 'important');
        if (gapVal >= 4 && gapVal <= 28) splitContainer.style.setProperty('gap', '0px', 'important');
        if (colGapVal >= 4 && colGapVal <= 28) splitContainer.style.setProperty('column-gap', '0px', 'important');
      }

      stripOuterCardBox(mainEl);

      const mainRect = mainEl.getBoundingClientRect();

      const descSeen = new Set([mainEl]);
      const descQueue = [];
      for (const child of mainEl.children) {
        if (!shouldSkipSubtree(child)) {
          descQueue.push({ el: child, depth: 1 });
        }
      }

      let dHead = 0;
      while (dHead < descQueue.length) {
        const { el: desc, depth } = descQueue[dHead];
        dHead += 1;
        if (!desc || descSeen.has(desc) || shouldSkipSubtree(desc)) continue;
        descSeen.add(desc);

        const dRect = desc.getBoundingClientRect();
        if (dRect.width >= mainRect.width * 0.55 && dRect.top <= 28 && dRect.bottom >= vh - 88) {
          stripOuterCardBox(desc);
        }

        if (depth < 16) {
          for (const child of desc.children) {
            if (!shouldSkipSubtree(child)) {
              descQueue.push({ el: child, depth: depth + 1 });
            }
          }
        }
      }

      const rightPaneLeft = Math.min(rightPaneRoot.getBoundingClientRect().left, mainRect.left);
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
          if (nRect.width > 0 && nRect.right <= rightPaneLeft + 8 && nRect.height >= vh - 80) {
            leftTargets.add(navEl);
          }
        }

        for (const leftEl of leftTargets) {
          leftEl.style.setProperty('margin', '0px', 'important');
          leftEl.style.setProperty('border-radius', '0px', 'important');
          leftEl.style.setProperty('height', 'calc(100vh - 40px)', 'important');
          leftEl.style.setProperty('min-height', 'calc(100vh - 40px)', 'important');
          leftEl.style.setProperty('max-height', 'calc(100vh - 40px)', 'important');

          const lSeen = new Set([leftEl]);
          const lList = [];
          collectShallowBfs(leftEl, 3, lSeen, lList);
          for (const inner of lList) {
            if (inner === leftEl) continue;
            const iRect = inner.getBoundingClientRect();
            if (iRect.width > 0 && iRect.right <= rightPaneLeft + 8 && iRect.height >= vh - 140) {
              inner.style.setProperty('margin', '0px', 'important');
              inner.style.setProperty('border-radius', '0px', 'important');
              if (iRect.height > vh - 42) {
                inner.style.setProperty('height', 'calc(100vh - 40px)', 'important');
                inner.style.setProperty('min-height', 'calc(100vh - 40px)', 'important');
                inner.style.setProperty('max-height', 'calc(100vh - 40px)', 'important');
              }
            }
          }
        }
      }
    }
  }

  // Option C: 40px Sidebar Footer Bar (closed Shadow DOM)
  function detectDarkTheme() {
    const html = document.documentElement;
    const body = document.body;
    if (html && html.classList.contains('__fb-dark-mode')) return true;
    if (body && body.classList.contains('__fb-dark-mode')) return true;
    return Boolean(window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches);
  }

  function isOpaqueBackground(bg) {
    if (!bg || bg === 'transparent') return false;
    const rgbaMatch = /^rgba\(\s*\d+\s*,\s*\d+\s*,\s*\d+\s*,\s*([0-9.]+)\s*\)$/i.exec(bg);
    if (rgbaMatch) {
      return parseFloat(rgbaMatch[1]) > 0.9;
    }
    return /^rgb\(/i.test(bg);
  }

  function findLeftSidebarNav(mainEl) {
    const mainLeft = mainEl ? mainEl.getBoundingClientRect().left : Infinity;
    const navEls = document.querySelectorAll('div[role="navigation"]');
    for (const navEl of navEls) {
      const rect = navEl.getBoundingClientRect();
      if (rect.width >= 180 && rect.right <= mainLeft + 16 && rect.height >= window.innerHeight - 100) {
        return navEl;
      }
    }
    return null;
  }

  function sampleSidebarSurfaceColor(navEl, isDark) {
    let cur = navEl;
    while (cur && cur !== document.documentElement) {
      const bg = window.getComputedStyle(cur).backgroundColor;
      if (isOpaqueBackground(bg)) {
        return bg;
      }
      cur = cur.parentElement;
    }
    if (document.body) {
      const bodyBg = window.getComputedStyle(document.body).backgroundColor;
      if (isOpaqueBackground(bodyBg)) return bodyBg;
    }
    return isDark ? '#242526' : '#ffffff';
  }

  const HOST_ID = 'messenger-mac-logout-host';
  let hostEl = null;
  let barEl = null;
  let observedMainEl = null;
  let mainResizeObserver = null;

  function ensureFooterMounted() {
    const parent = document.documentElement || document.body;
    if (!parent) return;

    if (!hostEl) {
      hostEl = document.createElement('div');
      hostEl.id = HOST_ID;
      hostEl.style.position = 'fixed';
      hostEl.style.left = '0px';
      hostEl.style.bottom = '0px';
      hostEl.style.height = '40px';
      hostEl.style.zIndex = '2147483647';
      hostEl.style.pointerEvents = 'auto';

      const shadow = hostEl.attachShadow({ mode: 'closed' });
      const style = document.createElement('style');
      style.textContent = `
        :host {
          all: initial;
          position: fixed;
          left: 0;
          bottom: 0;
          height: 40px;
          z-index: 2147483647;
          font-family: -apple-system, BlinkMacSystemFont, "SF Pro Text", "Helvetica Neue", sans-serif;
        }

        .footer-bar {
          box-sizing: border-box;
          width: 100%;
          height: 40px;
          padding: 0 12px;
          display: flex;
          align-items: center;
          justify-content: space-between;
          gap: 8px;
          user-select: none;
          transition: background-color 0.15s ease, border-color 0.15s ease;
        }

        .footer-bar[data-theme="dark"] {
          background: #242526;
          color: #b0b3b8;
          border-top: 1px solid rgba(255, 255, 255, 0.10);
          border-right: 1px solid rgba(255, 255, 255, 0.10);
        }

        .footer-bar[data-theme="light"] {
          background: #ffffff;
          color: #65676b;
          border-top: 1px solid rgba(0, 0, 0, 0.10);
          border-right: 1px solid rgba(0, 0, 0, 0.10);
        }

        .footer-bar[data-split="false"] {
          border-right: none;
        }

        .status {
          display: inline-flex;
          align-items: center;
          gap: 7px;
          min-width: 0;
          font-size: 12.5px;
          font-weight: 500;
          line-height: 1;
        }

        .status-dot {
          width: 8px;
          height: 8px;
          border-radius: 999px;
          background: #31a24c;
          flex-shrink: 0;
        }

        .status-text {
          overflow: hidden;
          text-overflow: ellipsis;
          white-space: nowrap;
        }

        .logout-btn {
          all: unset;
          box-sizing: border-box;
          display: inline-flex;
          align-items: center;
          gap: 6px;
          height: 28px;
          padding: 0 10px;
          border-radius: 7px;
          font-size: 12.5px;
          font-weight: 500;
          line-height: 1;
          cursor: pointer;
          flex-shrink: 0;
          background: transparent;
          transition: background-color 0.15s ease, color 0.15s ease, transform 0.1s ease;
        }

        .footer-bar[data-theme="dark"] .logout-btn {
          color: #e4e6eb;
        }

        .footer-bar[data-theme="dark"] .logout-btn:hover {
          background: rgba(255, 92, 92, 0.15);
          color: #ff6b6b;
        }

        .footer-bar[data-theme="light"] .logout-btn {
          color: #1c1e21;
        }

        .footer-bar[data-theme="light"] .logout-btn:hover {
          background: rgba(217, 48, 37, 0.10);
          color: #d93025;
        }

        .logout-btn:active {
          transform: scale(0.97);
        }

        .logout-btn:focus-visible {
          outline: 2px solid #0a84ff;
          outline-offset: 1px;
        }

        svg {
          width: 14px;
          height: 14px;
          flex-shrink: 0;
        }
      `;

      barEl = document.createElement('div');
      barEl.className = 'footer-bar';
      barEl.setAttribute('data-theme', 'dark');
      barEl.setAttribute('data-split', 'true');

      const statusEl = document.createElement('div');
      statusEl.className = 'status';
      statusEl.innerHTML = '<span class="status-dot" aria-hidden="true"></span><span class="status-text">Đã kết nối</span>';

      const buttonEl = document.createElement('button');
      buttonEl.type = 'button';
      buttonEl.className = 'logout-btn';
      buttonEl.title = 'Đăng xuất Facebook';
      buttonEl.setAttribute('aria-label', 'Đăng xuất Facebook');
      buttonEl.innerHTML = `
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4"/>
          <polyline points="16 17 21 12 16 7"/>
          <line x1="21" y1="12" x2="9" y2="12"/>
        </svg>
        <span>Đăng xuất</span>
      `;
      buttonEl.addEventListener('click', (event) => {
        event.preventDefault();
        event.stopPropagation();
        if (window.ipc && typeof window.ipc.postMessage === 'function') {
          window.ipc.postMessage(JSON.stringify({ token: IPC_TOKEN, action: 'logout' }));
        }
      });

      barEl.appendChild(statusEl);
      barEl.appendChild(buttonEl);
      shadow.appendChild(style);
      shadow.appendChild(barEl);
    }

    if (!hostEl.isConnected) {
      parent.appendChild(hostEl);
    }
  }

  function attachMainObserver(mainEl) {
    if (typeof ResizeObserver !== 'function') return;
    if (observedMainEl === mainEl) return;

    if (mainResizeObserver) {
      mainResizeObserver.disconnect();
    }
    observedMainEl = mainEl;
    if (!mainEl) return;

    mainResizeObserver = new ResizeObserver(scheduleSync);
    mainResizeObserver.observe(mainEl);
  }

  function syncFooter() {
    ensureFooterMounted();
    if (!hostEl || !barEl) return;

    const isDark = detectDarkTheme();
    const visible = isChatPath(window.location.pathname);
    hostEl.style.display = visible ? 'block' : 'none';
    barEl.setAttribute('data-theme', isDark ? 'dark' : 'light');

    const mainEl = document.querySelector('div[role="main"]');
    attachMainObserver(mainEl);

    const navEl = findLeftSidebarNav(mainEl);
    barEl.style.backgroundColor = sampleSidebarSurfaceColor(navEl, isDark);

    let sidebarWidth = 0;
    if (navEl) {
      sidebarWidth = navEl.getBoundingClientRect().right;
    } else if (mainEl) {
      sidebarWidth = Math.ceil(mainEl.getBoundingClientRect().left);
    }

    if (sidebarWidth >= 180) {
      hostEl.style.width = `${sidebarWidth}px`;
      barEl.setAttribute('data-split', 'true');
      return;
    }

    hostEl.style.width = '100%';
    barEl.setAttribute('data-split', 'false');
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

  let lastSentUnreadCount = -1;

  function hasUnreadBlueDot(rowEl) {
    const dots = rowEl.querySelectorAll('span, div');
    const limit = Math.min(dots.length, 40);
    for (let i = 0; i < limit; i += 1) {
      const el = dots[i];
      if (!el || el.children.length > 0) continue;
      const rect = el.getBoundingClientRect();
      if (rect.width < 6 || rect.width > 16 || rect.height < 6 || rect.height > 16) continue;
      if (Math.abs(rect.width - rect.height) > 2) continue;

      const cs = window.getComputedStyle(el);
      if (cs.backgroundImage && cs.backgroundImage !== 'none') continue;
      const br = parseFloat(cs.borderRadius) || 0;
      if (br < rect.width / 2 - 1) continue;

      const m = /^rgba?\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)(?:\s*,\s*([0-9.]+))?\s*\)$/i.exec(
        cs.backgroundColor || ''
      );
      if (!m) continue;
      const r = Number(m[1]);
      const g = Number(m[2]);
      const b = Number(m[3]);
      const a = m[4] === undefined ? 1 : Number(m[4]);
      if (a >= 0.85 && r <= 110 && g >= 60 && g <= 190 && b >= 200 && b - g >= 20) {
        return true;
      }
    }
    return false;
  }

  function isRowUnread(rowEl) {
    if (!rowEl) return false;
    const labelSelector =
      '[aria-label*="chưa đọc" i], [aria-label*="unread" i], [aria-label*="đánh dấu là đã đọc" i], [aria-label*="mark as read" i]';
    if (rowEl.matches(labelSelector) || rowEl.querySelector(labelSelector)) {
      return true;
    }
    return hasUnreadBlueDot(rowEl);
  }

  function countUnreadMessengerThreads() {
    if (!isChatPath(window.location.pathname)) return 0;

    const mainEl = document.querySelector('div[role="main"]');
    const mainLeft = mainEl ? mainEl.getBoundingClientRect().left : 420;
    const links = document.querySelectorAll('a[href*="/messages/t/"], a[href*="/messages/e2ee/t/"]');
    const seenThreads = new Set();
    let unreadCount = 0;

    for (const link of links) {
      let threadKey = '';
      try {
        threadKey = new URL(link.getAttribute('href') || '', window.location.href).pathname;
      } catch {
        continue;
      }
      if (!threadKey || seenThreads.has(threadKey)) continue;

      const rect = link.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0 || rect.left >= mainLeft) continue;
      seenThreads.add(threadKey);

      const rowEl = link.closest('[role="row"]') || link;
      if (isRowUnread(rowEl)) {
        unreadCount += 1;
      }
    }

    return unreadCount;
  }

  function syncUnreadCount() {
    const count = countUnreadMessengerThreads();
    if (count === lastSentUnreadCount) return;
    lastSentUnreadCount = count;
    if (window.ipc && typeof window.ipc.postMessage === 'function') {
      window.ipc.postMessage(JSON.stringify({ token: IPC_TOKEN, action: 'unread_count', count }));
    }
  }

  function syncAll() {
    if (!enforceSpaRoute()) return;
    hideBannerAndReclaimLayout();
    syncFooter();
    syncUnreadCount();
  }

  let syncPending = false;
  function scheduleSync() {
    if (syncPending) return;
    syncPending = true;
    requestAnimationFrame(() => {
      syncPending = false;
      syncAll();
    });
  }

  // SPA navigation guard (history.pushState / history.replaceState)
  const origPushState = window.history.pushState;
  const origReplaceState = window.history.replaceState;

  window.history.pushState = function pushStateWrapper(state, title, url) {
    if (url !== undefined && url !== null) {
      const nextUrl = new URL(String(url), window.location.href).toString();
      if (!isAllowedInPageUrl(nextUrl)) {
        return;
      }
      if (isChatPath(new URL(nextUrl).pathname)) {
        lastAllowedChatUrl = nextUrl;
      }
    }
    const result = origPushState.apply(this, arguments);
    scheduleSync();
    return result;
  };

  window.history.replaceState = function replaceStateWrapper(state, title, url) {
    if (url !== undefined && url !== null) {
      const nextUrl = new URL(String(url), window.location.href).toString();
      if (!isAllowedInPageUrl(nextUrl)) {
        return;
      }
      if (isChatPath(new URL(nextUrl).pathname)) {
        lastAllowedChatUrl = nextUrl;
      }
    }
    const result = origReplaceState.apply(this, arguments);
    scheduleSync();
    return result;
  };

  // Capture-phase click guard for non-chat Facebook links and explicit external links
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
        if (window.ipc && typeof window.ipc.postMessage === 'function') {
          window.ipc.postMessage(
            JSON.stringify({ token: IPC_TOKEN, action: 'open_external', url: parsed.toString() })
          );
        }
      }
    },
    true
  );

  setInterval(syncUnreadCount, 2000);

  window.addEventListener('popstate', scheduleSync);
  window.addEventListener('resize', scheduleSync, { passive: true });
  window.addEventListener('load', syncAll);

  if (window.matchMedia) {
    const mq = window.matchMedia('(prefers-color-scheme: dark)');
    if (typeof mq.addEventListener === 'function') {
      mq.addEventListener('change', scheduleSync);
    }
  }

  injectLockStyle();

  if (document.readyState === 'loading') {
    window.addEventListener('DOMContentLoaded', () => {
      syncAll();
      if (document.body) {
        const bodyObserver = new MutationObserver(scheduleSync);
        bodyObserver.observe(document.body, { childList: true, subtree: true });
      }
    }, { once: true });
  } else {
    syncAll();
    if (document.body) {
      const bodyObserver = new MutationObserver(scheduleSync);
      bodyObserver.observe(document.body, { childList: true, subtree: true });
    }
  }

  if (document.documentElement) {
    const docObserver = new MutationObserver(scheduleSync);
    docObserver.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ['class'],
      childList: true,
      subtree: false,
    });
  }
})();
