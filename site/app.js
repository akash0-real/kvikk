(() => {
  "use strict";

  const params = new URLSearchParams(window.location.search);
  const screenshotMode = params.get("screenshot") === "1";
  const forcedReducedMotion = params.get("reducedMotion") === "1";
  const initialParamP = params.has("p") ? Number.parseFloat(params.get("p")) : null;

  const reducedMotionQuery = window.matchMedia("(prefers-reduced-motion: reduce)");
  const coarsePointerQuery = window.matchMedia("(pointer: coarse)");

  function isReducedMotion() {
    return forcedReducedMotion || reducedMotionQuery.matches;
  }

  function isCoarsePointer() {
    return coarsePointerQuery.matches;
  }

  const headerEl = document.getElementById("corner-header");
  const brandTopBtn = document.getElementById("brand-top-btn");
  const headerInstallBtn = document.getElementById("header-install-btn");
  const finaleQuickstartBtn = document.getElementById("finale-quickstart-btn");
  const wipeSpineEl = document.getElementById("wipe-spine");
  const scrollTrackEl = document.getElementById("scroll-track");

  const dialogEl = document.getElementById("quickstart-dialog");
  const dialogCloseBtn = document.getElementById("dialog-close-btn");
  const dialogDoneBtn = document.getElementById("dialog-done-btn");
  const copyButtons = Array.from(document.querySelectorAll(".btn-copy"));

  const scenes = [1, 2, 3, 4, 5].map((num) => {
    const root = document.getElementById(`scene-${num}`);
    return {
      num,
      root,
      sceneLayer: root.querySelector('[data-layer="scene"]'),
      titleLayer: root.querySelector('[data-layer="cover-title"]'),
      midLayer: root.querySelector('[data-layer="mid"]'),
      nearLayer: root.querySelector('[data-layer="near"]'),
      copyLayer: root.querySelector(`[data-copy="${num}"]`)
    };
  });

  // One-way transition windows between the 5 chapters
  const TRANSITIONS = [
    { from: 0, to: 1, start: 0.14, end: 0.20 },
    { from: 1, to: 2, start: 0.36, end: 0.42 },
    { from: 2, to: 3, start: 0.58, end: 0.64 },
    { from: 3, to: 4, start: 0.80, end: 0.86 }
  ];

  // Rest-window bounds for each chapter
  const CHAPTER_SPANS = [
    { start: 0.00, end: 0.20 },
    { start: 0.14, end: 0.42 },
    { start: 0.36, end: 0.64 },
    { start: 0.58, end: 0.86 },
    { start: 0.80, end: 1.00 }
  ];

  const clamp01 = (v) => (v < 0 ? 0 : v > 1 ? 1 : v);
  const lerp = (a, b, t) => a + (b - a) * t;
  const smoothstep = (t) => {
    const c = clamp01(t);
    return c * c * (3 - 2 * c);
  };

  let targetP = Number.isFinite(initialParamP) ? clamp01(initialParamP) : 0;
  let currentP = targetP;
  let pointerTargetX = 0;
  let pointerTargetY = 0;
  let pointerX = 0;
  let pointerY = 0;
  let rafId = null;
  let lastTriggerEl = null;

  function maxScrollY() {
    const trackHeight = scrollTrackEl ? scrollTrackEl.offsetHeight : document.documentElement.scrollHeight;
    return Math.max(1, trackHeight - window.innerHeight);
  }

  function readScrollP() {
    return clamp01(window.scrollY / maxScrollY());
  }

  function scrollToP(p, smooth) {
    const clamped = clamp01(p);
    const y = Math.round(clamped * maxScrollY());
    window.scrollTo({
      top: y,
      behavior: smooth && !isReducedMotion() ? "smooth" : "instant"
    });
  }

  function setHeaderVisible(visible) {
    if (!headerEl) return;
    const isCurrentlyVisible = headerEl.classList.contains("is-visible");
    if (visible === isCurrentlyVisible) return;
    headerEl.classList.toggle("is-visible", visible);
    headerEl.setAttribute("aria-hidden", visible ? "false" : "true");
    if (visible) {
      headerEl.removeAttribute("inert");
    } else {
      headerEl.setAttribute("inert", "");
    }
  }

  function applySceneMotion(sceneObj, localP, px, py, reduced) {
    const t = clamp01(localP);
    const pFactor = reduced ? 0 : 1;

    // Distinct scroll speeds across z-scene, z-mid, z-near + opposing pointer parallax
    const sceneTx = (lerp(-1.2, 1.2, t) + px * 0.45 * pFactor).toFixed(3);
    const sceneTy = (lerp(-1.0, 1.0, t) + py * 0.35 * pFactor).toFixed(3);
    const sceneScale = (1.02 + t * 0.025).toFixed(4);
    sceneObj.sceneLayer.style.transform = `translate3d(${sceneTx}%, ${sceneTy}%, 0) scale(${sceneScale})`;

    const midTx = (lerp(2.4, -2.6, t) - px * 1.15 * pFactor).toFixed(3);
    const midTy = (lerp(2.2, -1.8, t) - py * 0.9 * pFactor).toFixed(3);
    sceneObj.midLayer.style.transform = `translate3d(${midTx}%, ${midTy}%, 0)`;

    const nearTx = (lerp(4.2, -5.2, t) - px * 2.35 * pFactor).toFixed(3);
    const nearTy = (lerp(3.2, -2.8, t) - py * 1.75 * pFactor).toFixed(3);
    sceneObj.nearLayer.style.transform = `translate3d(${nearTx}%, ${nearTy}%, 0)`;

    if (sceneObj.titleLayer) {
      // Cover title drifts upward and gently fades as scroll advances out of Beat 0
      const titleDriftY = (-t * 14).toFixed(3);
      const titleOpacity = clamp01(1 - t * 1.35).toFixed(3);
      sceneObj.titleLayer.style.transform = `translate3d(${(px * 0.65 * pFactor).toFixed(3)}%, ${titleDriftY}%, 0)`;
      sceneObj.titleLayer.style.opacity = titleOpacity;
    }

    if (sceneObj.copyLayer) {
      const copyOffsetY = reduced ? 0 : lerp(10, -10, t);
      sceneObj.copyLayer.style.transform =
        sceneObj.copyLayer.classList.contains("copy-top-center") ||
        sceneObj.copyLayer.classList.contains("copy-finale")
          ? window.innerWidth <= 820
            ? `translate3d(0, ${copyOffsetY.toFixed(2)}px, 0)`
            : `translate3d(-50%, ${copyOffsetY.toFixed(2)}px, 0)`
          : `translate3d(0, ${copyOffsetY.toFixed(2)}px, 0)`;
    }
  }

  function renderAt(p) {
    const progress = clamp01(p);
    const reduced = isReducedMotion();

    // Keep top corner chrome completely hidden at p = 0; reveal once scrolling starts
    setHeaderVisible(progress > 0.03);

    // Determine whether we are inside a one-way wipe transition or resting in a single chapter
    let activeTransition = null;
    for (let i = 0; i < TRANSITIONS.length; i += 1) {
      const tr = TRANSITIONS[i];
      if (progress >= tr.start && progress < tr.end) {
        activeTransition = tr;
        break;
      }
    }

    let primaryIndex = 0;
    if (!activeTransition) {
      if (progress < TRANSITIONS[0].start) primaryIndex = 0;
      else if (progress < TRANSITIONS[1].start) primaryIndex = 1;
      else if (progress < TRANSITIONS[2].start) primaryIndex = 2;
      else if (progress < TRANSITIONS[3].start) primaryIndex = 3;
      else primaryIndex = 4;
    }

    for (let i = 0; i < scenes.length; i += 1) {
      const s = scenes[i];
      const span = CHAPTER_SPANS[i];
      const localP = clamp01((progress - span.start) / (span.end - span.start));

      if (activeTransition && i === activeTransition.from) {
        s.root.classList.add("is-active");
        s.root.style.zIndex = "10";
        s.root.style.clipPath = "none";
        applySceneMotion(s, localP, pointerX, pointerY, reduced);
      } else if (activeTransition && i === activeTransition.to) {
        const wipeT = smoothstep((progress - activeTransition.start) / (activeTransition.end - activeTransition.start));
        const clipLeftPct = ((1 - wipeT) * 100).toFixed(3);
        s.root.classList.add("is-active");
        s.root.style.zIndex = "20";
        // Strict right-to-left architectural shutter wipe: zero pre-wipe flashes
        s.root.style.clipPath = `inset(0 0 0 ${clipLeftPct}%)`;
        applySceneMotion(s, localP, pointerX, pointerY, reduced);
      } else if (!activeTransition && i === primaryIndex) {
        s.root.classList.add("is-active");
        s.root.style.zIndex = "10";
        s.root.style.clipPath = "none";
        applySceneMotion(s, localP, pointerX, pointerY, reduced);
      } else {
        // Cull inactive scenes completely
        s.root.classList.remove("is-active");
        s.root.style.zIndex = "";
        s.root.style.clipPath = "none";
      }
    }

    // Solid architectural shutter spine traveling cleanly across the viewport during transitions
    if (activeTransition && wipeSpineEl) {
      const wipeT = smoothstep((progress - activeTransition.start) / (activeTransition.end - activeTransition.start));
      const spineX = lerp(100, -8, wipeT);
      wipeSpineEl.style.visibility = "visible";
      wipeSpineEl.style.transform = `translate3d(${spineX.toFixed(3)}vw, 0, 0)`;
    } else if (wipeSpineEl) {
      wipeSpineEl.style.visibility = "hidden";
      wipeSpineEl.style.transform = "translate3d(-120%, 0, 0)";
    }
  }

  function tick() {
    rafId = null;
    const reduced = isReducedMotion() || screenshotMode;

    if (reduced) {
      currentP = targetP;
      pointerX = 0;
      pointerY = 0;
    } else {
      currentP += (targetP - currentP) * 0.16;
      if (Math.abs(targetP - currentP) < 0.0002) {
        currentP = targetP;
      }
      pointerX += (pointerTargetX - pointerX) * 0.1;
      pointerY += (pointerTargetY - pointerY) * 0.1;
      if (Math.abs(pointerTargetX - pointerX) < 0.001) pointerX = pointerTargetX;
      if (Math.abs(pointerTargetY - pointerY) < 0.001) pointerY = pointerTargetY;
    }

    renderAt(currentP);

    const needsMoreFrames =
      !reduced &&
      (Math.abs(targetP - currentP) > 0.0002 ||
        Math.abs(pointerTargetX - pointerX) > 0.001 ||
        Math.abs(pointerTargetY - pointerY) > 0.001);

    if (needsMoreFrames) {
      rafId = window.requestAnimationFrame(tick);
    }
  }

  function scheduleRender() {
    if (rafId === null) {
      rafId = window.requestAnimationFrame(tick);
    }
  }

  // Scroll listener
  window.addEventListener(
    "scroll",
    () => {
      if (screenshotMode && Number.isFinite(initialParamP)) return;
      targetP = readScrollP();
      scheduleRender();
    },
    { passive: true }
  );

  window.addEventListener("resize", () => {
    renderAt(currentP);
  });

  // Subtle opposing pointer parallax on fine pointers when motion is enabled
  window.addEventListener(
    "pointermove",
    (event) => {
      if (isReducedMotion() || isCoarsePointer() || screenshotMode) return;
      const nx = (event.clientX / window.innerWidth) * 2 - 1;
      const ny = (event.clientY / window.innerHeight) * 2 - 1;
      pointerTargetX = Math.max(-1, Math.min(1, nx));
      pointerTargetY = Math.max(-1, Math.min(1, ny));
      scheduleRender();
    },
    { passive: true }
  );

  // Header & Finale actions
  if (brandTopBtn) {
    brandTopBtn.addEventListener("click", () => {
      scrollToP(0, true);
    });
  }

  function openQuickstart(triggerEl) {
    if (!dialogEl) return;
    lastTriggerEl = triggerEl || document.activeElement;
    if (typeof dialogEl.showModal === "function") {
      if (!dialogEl.open) {
        dialogEl.showModal();
      }
    } else {
      dialogEl.setAttribute("open", "");
    }
  }

  function closeQuickstart() {
    if (!dialogEl) return;
    if (typeof dialogEl.close === "function" && dialogEl.open) {
      dialogEl.close();
    } else {
      dialogEl.removeAttribute("open");
    }
    if (lastTriggerEl && typeof lastTriggerEl.focus === "function") {
      lastTriggerEl.focus();
    }
  }

  if (headerInstallBtn) {
    headerInstallBtn.addEventListener("click", () => openQuickstart(headerInstallBtn));
  }
  if (finaleQuickstartBtn) {
    finaleQuickstartBtn.addEventListener("click", () => openQuickstart(finaleQuickstartBtn));
  }
  if (dialogCloseBtn) {
    dialogCloseBtn.addEventListener("click", closeQuickstart);
  }
  if (dialogDoneBtn) {
    dialogDoneBtn.addEventListener("click", closeQuickstart);
  }

  // Fallback light-dismiss on backdrop click for browsers without closedby="any"
  if (dialogEl) {
    dialogEl.addEventListener("click", (event) => {
      if (event.target === dialogEl) {
        closeQuickstart();
      }
    });
  }

  // Copy-to-clipboard buttons inside Quickstart dialog
  copyButtons.forEach((btn) => {
    btn.addEventListener("click", async () => {
      const targetId = btn.getAttribute("data-copy-target");
      const codeEl = targetId ? document.getElementById(targetId) : null;
      if (!codeEl) return;
      const text = codeEl.textContent || "";
      try {
        await navigator.clipboard.writeText(text);
        btn.textContent = "Copied";
        window.setTimeout(() => {
          btn.textContent = "Copy";
        }, 1600);
      } catch (_err) {
        btn.textContent = "Select text";
        window.setTimeout(() => {
          btn.textContent = "Copy";
        }, 1600);
      }
    });
  });

  // Deterministic QA text-box collector for ?screenshot=1
  function collectQATextBoxes() {
    const selectors = [
      ".corner-header.is-visible .brand-name",
      ".corner-header.is-visible .btn-primary",
      ".corner-header.is-visible .btn-outline",
      ".scene.is-active .cover-wordmark",
      ".scene.is-active .cover-subtitle",
      ".scene.is-active .chapter-heading",
      ".scene.is-active .chapter-body",
      ".scene.is-active .btn-primary"
    ];
    const boxes = [];
    selectors.forEach((sel) => {
      document.querySelectorAll(sel).forEach((el) => {
        const rect = el.getBoundingClientRect();
        if (rect.width < 2 || rect.height < 2) return;
        const style = window.getComputedStyle(el);
        if (style.visibility === "hidden" || Number.parseFloat(style.opacity) < 0.05) return;
        boxes.push({
          label: (el.textContent || "").trim().slice(0, 48),
          color: style.color,
          fontSize: Number.parseFloat(style.fontSize),
          fontWeight: style.fontWeight,
          x0: Math.round(rect.left),
          y0: Math.round(rect.top),
          x1: Math.round(rect.right),
          y1: Math.round(rect.bottom)
        });
      });
    });
    window.__QA_TEXT_BOXES__ = boxes;
  }

  // Initial boot
  if (Number.isFinite(initialParamP)) {
    scrollToP(targetP, false);
    currentP = targetP;
  } else {
    targetP = readScrollP();
    currentP = targetP;
  }

  renderAt(currentP);

  if (screenshotMode) {
    Promise.resolve(document.fonts ? document.fonts.ready : null).then(() => {
      window.requestAnimationFrame(() => {
        window.requestAnimationFrame(() => {
          renderAt(currentP);
          collectQATextBoxes();
          document.body.id = "screenshot-ready";
        });
      });
    });
  }
})();
