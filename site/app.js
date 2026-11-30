/* MercuryChat site: animations and live data from the GitHub repository. */
(() => {
  "use strict";

  const REPO = "armysarge/mercurychat";
  const API = "https://api.github.com/repos/" + REPO;
  const RAW = "https://raw.githubusercontent.com/" + REPO + "/main/";
  const CACHE_MS = 10 * 60 * 1000; // GitHub allows 60 unauthenticated requests an hour.
  const HIDDEN = /\bvar(a|ac)\b/i; // Never show these names on the site.

  const $ = (s, r = document) => r.querySelector(s);
  const $$ = (s, r = document) => Array.from(r.querySelectorAll(s));
  const root = document.documentElement;
  const motionQuery = window.matchMedia("(prefers-reduced-motion: reduce)");
  let reduced = motionQuery.matches;
  motionQuery.addEventListener("change", (e) => { reduced = e.matches; });
  const finePointer = window.matchMedia("(pointer: fine)").matches;

  const store = {
    get(k) { try { return JSON.parse(localStorage.getItem(k)); } catch (e) { return null; } },
    set(k, v) { try { localStorage.setItem(k, JSON.stringify(v)); } catch (e) { /* private mode */ } },
  };

  /* ---------------- Theme ---------------- */
  const themeBtn = $("#theme-toggle");
  const setScheme = (s, save) => {
    root.dataset.scheme = s;
    themeBtn.setAttribute("aria-label", s === "light" ? "Switch to the Midnight theme" : "Switch to the Daylight theme");
    if (save) { try { localStorage.setItem("mc-theme", s); } catch (e) {} }
    window.dispatchEvent(new Event("schemechange"));
  };
  setScheme(root.dataset.scheme || "dark", false);
  themeBtn.addEventListener("click", () => {
    const next = root.dataset.scheme === "light" ? "dark" : "light";
    if (document.startViewTransition && !reduced) document.startViewTransition(() => setScheme(next, true));
    else setScheme(next, true);
  });
  window.matchMedia("(prefers-color-scheme: light)").addEventListener("change", (e) => {
    let saved = null;
    try { saved = localStorage.getItem("mc-theme"); } catch (err) {}
    if (!saved) setScheme(e.matches ? "light" : "dark", false);
  });

  /* ---------------- Split headline ---------------- */
  $$(".split").forEach((el) => {
    let i = 0;
    const label = el.textContent.replace(/\s+/g, " ").trim();
    const walk = (node) => {
      Array.from(node.childNodes).forEach((n) => {
        if (n.nodeType === 3) {
          const frag = document.createDocumentFragment();
          n.textContent.split(/(\s+)/).forEach((part) => {
            if (!part) return;
            if (/^\s+$/.test(part)) { frag.appendChild(document.createTextNode(part)); return; }
            const w = document.createElement("span");
            w.className = "w";
            w.setAttribute("aria-hidden", "true");
            const inner = document.createElement("span");
            inner.style.setProperty("--i", i++);
            inner.textContent = part;
            w.appendChild(inner);
            frag.appendChild(w);
          });
          node.replaceChild(frag, n);
        } else if (n.nodeType === 1) walk(n);
      });
    };
    walk(el);
    el.setAttribute("aria-label", label);
    requestAnimationFrame(() => requestAnimationFrame(() => el.classList.add("in")));
  });

  /* ---------------- Reveal on scroll ---------------- */
  const io = new IntersectionObserver((entries) => {
    entries.forEach((e) => { if (e.isIntersecting) { e.target.classList.add("in"); io.unobserve(e.target); } });
  }, { rootMargin: "0px 0px -8% 0px", threshold: 0.08 });
  const observeReveals = (scope) => $$(".reveal:not(.in)", scope).forEach((el) => io.observe(el));
  observeReveals(document);

  /* ---------------- Nav, progress bar, hero tilt ---------------- */
  const nav = $("#nav");
  const bar = $(".progress span");
  const heroShot = $("#hero-shot .window");
  const onScroll = () => {
    const y = window.scrollY;
    const max = document.documentElement.scrollHeight - innerHeight;
    bar.style.setProperty("--p", max > 0 ? (y / max).toFixed(4) : 0);
    nav.classList.toggle("scrolled", y > 8);
    if (heroShot) {
      if (reduced) { heroShot.style.setProperty("--tilt", "0deg"); heroShot.style.setProperty("--scale", 1); return; }
      const top = heroShot.getBoundingClientRect().top;
      const p = Math.min(1, Math.max(0, 1 - (top - 90) / (innerHeight * 0.6)));
      heroShot.style.setProperty("--tilt", (18 * (1 - p)).toFixed(2) + "deg");
      heroShot.style.setProperty("--scale", (0.93 + 0.07 * p).toFixed(4));
    }
  };
  window.addEventListener("scroll", onScroll, { passive: true });
  window.addEventListener("resize", onScroll);
  onScroll();

  const navLinks = $$(".nav nav a");
  const sectionIO = new IntersectionObserver((entries) => {
    entries.forEach((e) => {
      if (!e.isIntersecting) return;
      navLinks.forEach((a) => {
        const on = a.getAttribute("href") === "#" + e.target.id;
        a.classList.toggle("active", on);
        if (on) a.setAttribute("aria-current", "true"); else a.removeAttribute("aria-current");
      });
    });
  }, { rootMargin: "-45% 0px -50% 0px" });
  navLinks.forEach((a) => { const s = $(a.getAttribute("href")); if (s) sectionIO.observe(s); });

  /* ---------------- Copy command ---------------- */
  $$(".copy").forEach((b) => {
    b.addEventListener("click", async () => {
      const text = $(b.dataset.copy).textContent.trim();
      try {
        await navigator.clipboard.writeText(text);
        b.classList.add("done");
        b.setAttribute("aria-label", "Copied");
        setTimeout(() => { b.classList.remove("done"); b.setAttribute("aria-label", "Copy the git clone command"); }, 1800);
      } catch (e) {
        const r = document.createRange(); r.selectNodeContents($(b.dataset.copy));
        const s = getSelection(); s.removeAllRanges(); s.addRange(r);
      }
    });
  });

  /* ---------------- Waterfall ---------------- */
  (() => {
    const canvas = $("#waterfall");
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    const COLS = 240, ROWS = 150;
    const off = document.createElement("canvas");
    off.width = COLS; off.height = ROWS;
    const octx = off.getContext("2d");
    const row = octx.createImageData(COLS, 1);
    let ramp = [];

    const hex = (h) => {
      h = h.trim().replace("#", "");
      if (h.length === 3) h = h.split("").map((c) => c + c).join("");
      return [0, 2, 4].map((i) => parseInt(h.substr(i, 2), 16));
    };
    // A few "stations": wide bursts taking turns like an ARQ exchange, plus narrow carriers.
    const stations = [
      { c: 0.16, w: 0.05, period: 90, on: 38, phase: 0, p: 0.7 },
      { c: 0.16, w: 0.05, period: 90, on: 22, phase: 50, p: 0.5 },
      { c: 0.80, w: 0.06, period: 140, on: 70, phase: 20, p: 0.6 },
      { c: 0.92, w: 0.006, period: 300, on: 260, phase: 0, p: 0.6 },
      { c: 0.36, w: 0.015, period: 220, on: 30, phase: 120, p: 0.4 },
      { c: 0.62, w: 0.02, period: 180, on: 60, phase: 70, p: 0.45 },
    ];
    let t = 0;
    const step = () => {
      t++;
      const d = row.data;
      for (let x = 0; x < COLS; x++) {
        const f = x / COLS;
        let v = 0.12 + Math.random() * 0.14 + 0.04 * Math.sin(f * 30 + t * 0.02);
        for (const s of stations) {
          const local = (t + s.phase) % s.period;
          if (local < s.on) {
            const dist = Math.abs(f - s.c) / s.w;
            if (dist < 1) {
              const edge = Math.min(1, (1 - dist) * 6);
              const env = Math.min(1, local / 3, (s.on - local) / 3);
              v += s.p * edge * env * (0.75 + Math.random() * 0.25) * (0.85 + 0.15 * Math.sin(x * 2.1));
            }
          }
        }
        v = Math.max(0, Math.min(1, v));
        const c = ramp[(v * 255) | 0];
        const i = x * 4;
        d[i] = c[0]; d[i + 1] = c[1]; d[i + 2] = c[2]; d[i + 3] = 255;
      }
      octx.drawImage(off, 0, 0, COLS, ROWS - 1, 0, 1, COLS, ROWS - 1);
      octx.putImageData(row, 0, 0);
    };
    const buildRamp = () => {
      const cs = getComputedStyle(root);
      const stops = ["--band-to", "--waterfall-low", "--accent", "--waterfall-high"].map((k) => hex(cs.getPropertyValue(k)));
      const pos = [0, 0.28, 0.68, 1];
      ramp = [];
      for (let i = 0; i < 256; i++) {
        const tt = i / 255;
        let k = 0;
        while (k < pos.length - 2 && tt > pos[k + 1]) k++;
        const f = (tt - pos[k]) / (pos[k + 1] - pos[k]);
        ramp.push(stops[k].map((c, j) => Math.round(c + (stops[k + 1][j] - c) * f)));
      }
      for (let r = 0; r < ROWS; r++) step(); // fill the screen before showing it
    };
    const draw = () => ctx.drawImage(off, 0, 0, canvas.width, canvas.height);
    const resize = () => {
      const r = canvas.getBoundingClientRect();
      canvas.width = Math.max(1, Math.round(r.width / 2));
      canvas.height = Math.max(1, Math.round(r.height / 2));
      draw();
    };

    let visible = true, last = 0, raf = 0;
    const loop = (now) => {
      raf = 0;
      if (!visible || reduced || document.hidden) return;
      if (now - last > 40) { step(); draw(); last = now; }
      raf = requestAnimationFrame(loop);
    };
    const start = () => { if (!raf && !reduced) raf = requestAnimationFrame(loop); };

    buildRamp();
    resize();
    window.addEventListener("resize", resize);
    window.addEventListener("schemechange", () => { buildRamp(); draw(); });
    new IntersectionObserver(([e]) => { visible = e.isIntersecting; if (visible) start(); }).observe(canvas);
    document.addEventListener("visibilitychange", start);
    motionQuery.addEventListener("change", start);
    start();
  })();

  /* ---------------- Magnetic button ---------------- */
  if (finePointer) {
    $$(".magnetic").forEach((b) => {
      b.addEventListener("pointermove", (e) => {
        if (reduced) return;
        const r = b.getBoundingClientRect();
        b.style.transform = `translate(${(e.clientX - r.left - r.width / 2) * 0.16}px, ${(e.clientY - r.top - r.height / 2) * 0.28}px)`;
      });
      b.addEventListener("pointerleave", () => { b.style.transform = ""; });
    });
  }

  /* ---------------- Frequency readout ---------------- */
  (() => {
    const el = $("#freq-readout");
    if (!el) return;
    const dials = [14074000, 7047500, 10142000, 18104000, 21074000, 3573000];
    let idx = 0, cur = dials[0], timer = 0;
    const fmt = (hz) => {
      const mhz = Math.floor(hz / 1e6), khz = Math.floor((hz % 1e6) / 1e3), h = Math.round(hz % 1e3);
      return `${mhz}.${String(khz).padStart(3, "0")}.${String(h).padStart(3, "0")}`;
    };
    const tune = () => {
      idx = (idx + 1) % dials.length;
      const from = cur, to = dials[idx], t0 = performance.now(), dur = 1400;
      const tick = (now) => {
        const p = Math.min(1, (now - t0) / dur);
        cur = from + (to - from) * (1 - Math.pow(1 - p, 4));
        el.textContent = fmt(cur - (cur % 100));
        if (p < 1) requestAnimationFrame(tick);
      };
      requestAnimationFrame(tick);
    };
    new IntersectionObserver(([e]) => {
      clearInterval(timer);
      if (e.isIntersecting && !reduced) timer = setInterval(tune, 3600);
    }).observe(el);
  })();

  /* ---------------- Chat demo + signal path ---------------- */
  (() => {
    const demo = $(".chat-demo");
    const path = $("#signal-path");
    if (!demo || !path) return;
    const steps = $$(".chat-steps span", demo);
    const bubbles = $$(".bubble", demo);
    const receipts = $$(".receipt", demo);
    const nodes = $$("li", path);
    const caret = $(".caret", demo);
    let running = false, timers = [];
    const at = (ms, fn) => timers.push(setTimeout(fn, ms));
    const lightPath = (n) => {
      nodes.forEach((li, i) => li.classList.toggle("on", n >= 0 && i <= n));
      path.style.setProperty("--fill", n < 0 ? 0 : n / (nodes.length - 1));
    };
    const reset = () => {
      timers.forEach(clearTimeout); timers = [];
      steps.forEach((s) => s.classList.remove("on", "done"));
      bubbles.forEach((b) => b.classList.remove("show"));
      receipts.forEach((r) => { r.textContent = "Sending…"; r.classList.remove("ok"); });
      caret.textContent = "Message to SIM1";
      lightPath(-1);
    };
    const finalState = () => {
      steps.forEach((s) => s.classList.add("on", "done"));
      bubbles.forEach((b) => b.classList.add("show"));
      receipts.forEach((r) => { r.textContent = "✓✓ Delivered to remote app"; r.classList.add("ok"); });
      lightPath(nodes.length - 1);
    };
    const typeInto = (text, start, per) => {
      for (let i = 0; i <= text.length; i++) at(start + i * per, () => { caret.textContent = text.slice(0, i) || "Message to SIM1"; });
      return start + text.length * per;
    };
    const send = (b, r, start) => {
      at(start, () => { caret.textContent = "Message to SIM1"; bubbles[b].classList.add("show"); lightPath(0); });
      at(start + 600, () => lightPath(1));
      at(start + 1300, () => { lightPath(2); receipts[r].textContent = "Sent"; });
      at(start + 2100, () => { lightPath(3); receipts[r].textContent = "✓✓ Delivered to remote app"; receipts[r].classList.add("ok"); });
      return start + 2100;
    };
    const run = () => {
      reset();
      let t = 300;
      steps.forEach((s, i) => at(t + i * 500, () => { s.classList.add("on"); if (i) steps[i - 1].classList.add("done"); if (i === steps.length - 1) s.classList.add("done"); }));
      t += steps.length * 500 + 200;
      t = typeInto("Good afternoon from N0CALL, testing MercuryChat…", t, 28);
      t = send(0, 0, t + 250);
      at(t + 1100, () => bubbles[1].classList.add("show"));
      t = typeInto("Signal looks clean here. 73!", t + 1900, 45);
      t = send(2, 1, t + 250);
      at(t + 5000, () => { if (running) run(); });
    };
    new IntersectionObserver(([e]) => {
      if (reduced) { finalState(); return; }
      if (e.isIntersecting && !running) { running = true; run(); }
      else if (!e.isIntersecting && running) { running = false; reset(); }
    }, { threshold: 0.35 }).observe(demo);
  })();

  /* ---------------- GitHub ---------------- */
  async function cached(key, url, parse) {
    const hit = store.get(key);
    if (hit && Date.now() - hit.t < CACHE_MS) return hit.d;
    try {
      const res = await fetch(url, { headers: parse === "json" ? { Accept: "application/vnd.github+json" } : {} });
      if (!res.ok) throw new Error(res.status);
      const d = parse === "json" ? await res.json() : await res.text();
      store.set(key, { t: Date.now(), d });
      return d;
    } catch (err) {
      if (hit) return hit.d;
      throw err;
    }
  }
  const gh = (path) => cached("mc-gh:" + path, API + path, "json");

  const rel = (date) => {
    const s = (new Date(date).getTime() - Date.now()) / 1000;
    const fmt = new Intl.RelativeTimeFormat("en", { numeric: "auto" });
    const units = [["year", 31536000], ["month", 2592000], ["week", 604800], ["day", 86400], ["hour", 3600], ["minute", 60]];
    for (const [u, n] of units) if (Math.abs(s) >= n) return fmt.format(Math.round(s / n), u);
    return "just now";
  };
  const bytes = (n) => n >= 1048576 ? (n / 1048576).toFixed(1) + " MB" : Math.max(1, Math.round(n / 1024)) + " KB";
  const countUp = (el, value) => {
    if (reduced) { el.textContent = value.toLocaleString(); return; }
    const t0 = performance.now(), dur = 1400;
    const tick = (now) => {
      const p = Math.min(1, (now - t0) / dur);
      el.textContent = Math.round(value * (1 - Math.pow(1 - p, 3))).toLocaleString();
      if (p < 1) requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  };
  const setStat = (name, value, small) => {
    $$(`[data-stat="${name}"]`).forEach((el) => {
      if (el.hasAttribute("data-count") && typeof value === "number") {
        new IntersectionObserver(([e], o) => { if (e.isIntersecting) { o.disconnect(); countUp(el, value); } }).observe(el);
      } else {
        el.textContent = typeof value === "number" ? value.toLocaleString() : value;
      }
      if (small) el.classList.add("small");
    });
  };

  // Repository numbers.
  gh("").then((r) => {
    setStat("stars", r.stargazers_count);
    setStat("forks", r.forks_count);
    setStat("issues", r.open_issues_count);
    $(".star-pill").setAttribute("aria-label", `Star MercuryChat on GitHub (${r.stargazers_count.toLocaleString()} stars)`);
  }).catch(() => {
    $$('[data-stat="stars"],[data-stat="forks"],[data-stat="issues"]').forEach((el) => { el.textContent = "—"; });
  });

  // Commits.
  gh("/commits?per_page=20").then((list) => {
    const ul = $("#commits");
    ul.textContent = "";
    if (list[0]) setStat("pushed", rel(list[0].commit.committer.date), true);
    list.filter((c) => !HIDDEN.test(c.commit.message)).slice(0, 6).forEach((c, i) => {
      const li = document.createElement("li");
      li.className = "commit reveal";
      li.style.setProperty("--d", i * 0.05 + "s");
      const a = document.createElement("a");
      a.href = c.html_url; a.rel = "noopener";
      const sha = document.createElement("span"); sha.className = "sha"; sha.textContent = c.sha.slice(0, 7);
      const msg = document.createElement("span"); msg.className = "msg"; msg.textContent = c.commit.message.split("\n")[0];
      const when = document.createElement("time"); when.className = "when";
      when.dateTime = c.commit.committer.date; when.textContent = rel(c.commit.committer.date);
      a.append(sha, msg, when);
      li.appendChild(a);
      ul.appendChild(li);
    });
    observeReveals(ul);
  }).catch(() => {
    const ul = $("#commits");
    ul.textContent = "";
    const li = document.createElement("li"); li.className = "commit";
    const a = document.createElement("a"); a.href = "https://github.com/" + REPO + "/commits/main"; a.rel = "noopener";
    a.append(Object.assign(document.createElement("span"), { className: "sha", textContent: "main" }),
      Object.assign(document.createElement("span"), { className: "msg", textContent: "See the latest commits on GitHub" }),
      Object.assign(document.createElement("span"), { className: "when", textContent: "→" }));
    li.appendChild(a); ul.appendChild(li);
    setStat("pushed", "—");
  });

  // Changelog: the newest section of CHANGELOG.md on main.
  (() => {
    const title = $("#changelog-title");
    const list = $("#changelog-list");
    const esc = (s) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
    const shorten = (s, max) => {
      if (s.length <= max) return s;
      const cut = s.slice(0, max);
      const dot = cut.lastIndexOf(". ");
      let out = dot > max * 0.4 ? cut.slice(0, dot + 1) : cut.replace(/\s+\S*$/, "") + "…";
      if ((out.match(/\*\*/g) || []).length % 2) out = out.replace(/\*\*(?!.*\*\*)/, "");
      if ((out.match(/`/g) || []).length % 2) out = out.replace(/`(?!.*`)/, "");
      return out;
    };
    const inline = (s) => esc(s).replace(/\*\*(.+?)\*\*/g, "<strong>$1</strong>").replace(/`(.+?)`/g, "<code>$1</code>");
    cached("mc-changelog", RAW + "CHANGELOG.md", "text").then((md) => {
      const sections = md.split(/^## /m).slice(1);
      const first = sections.find((s) => !HIDDEN.test(s.split("\n")[0]));
      if (!first) throw new Error("empty");
      const lines = first.split("\n");
      const head = lines[0].trim();
      const bullets = lines.slice(1).filter((l) => /^- /.test(l)).map((l) => l.slice(2).trim()).filter((l) => !HIDDEN.test(l));
      title.textContent = "";
      let m;
      if ((m = head.match(/^Unreleased:?\s*(.*)$/i))) {
        title.append(Object.assign(document.createElement("span"), { className: "tag", textContent: "Unreleased" }), m[1].charAt(0).toUpperCase() + m[1].slice(1));
      } else if ((m = head.match(/^v?([\d.]+)\s*[—–-]\s*(.*)$/))) {
        title.append(Object.assign(document.createElement("span"), { className: "tag", textContent: "v" + m[1] }), m[2]);
      } else {
        title.textContent = head;
      }
      list.innerHTML = bullets.slice(0, 6).map((b) => `<li>${inline(shorten(b, 230))}</li>`).join("");
    }).catch(() => {
      title.textContent = "See the changelog on GitHub";
      list.textContent = "";
    });
  })();

  // Releases and downloads.
  const os = (() => {
    const p = (navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || "";
    const ua = navigator.userAgent;
    if (/android|iphone|ipad|ipod/i.test(ua)) return "mobile";
    if (/win/i.test(p) || /windows/i.test(ua)) return "windows";
    if (/mac/i.test(p)) return "mac";
    if (/linux|x11/i.test(p + ua)) return /arch/i.test(ua) ? "arch" : "debian";
    return "";
  })();
  const mineCard = $(`.dl-card[data-os="${os}"]`);
  if (mineCard) mineCard.classList.add("yours");

  const classify = (name) => {
    if (/\.(exe|msi)$/i.test(name)) return "windows";
    if (/\.deb$/i.test(name)) return "debian";
    if (/\.pkg\.tar\.(zst|xz|gz)$/i.test(name)) return "arch";
    return null;
  };
  const OS_NAME = { windows: "Windows", debian: "Linux (.deb)", arch: "Arch Linux" };
  const PLATFORMS = "Windows · Ubuntu 22.04 / 24.04 · Debian 12 · Arch";

  gh("/releases?per_page=10").then((list) => {
    const relse = (list || []).find((r) => !r.draft);
    const summary = $("#release-summary");
    const hero = $("#hero-download");
    if (!relse) {
      summary.textContent = "The first public beta is planned for mid-December 2026. Watch the repository on GitHub to hear when it lands.";
      setStat("release", "Beta Dec 2026", true);
      $("#hero-version").textContent = "Public beta mid-December 2026 · " + PLATFORMS;
      $("#dl-all").textContent = "Watch the repository on GitHub";
      $("#dl-all").href = "https://github.com/" + REPO;
      return;
    }
    setStat("release", relse.tag_name, true);
    $("#hero-version").textContent = `${relse.tag_name}${relse.prerelease ? " (pre-release)" : ""} · ${PLATFORMS}`;
    const total = relse.assets.reduce((n, a) => n + (a.download_count || 0), 0);
    summary.textContent = `${relse.name || relse.tag_name}${relse.prerelease ? " (pre-release)" : ""}, published ${rel(relse.published_at)}` +
      (total ? ` · ${total.toLocaleString()} downloads` : "") + ".";
    $("#dl-all").href = relse.html_url;
    $("#dl-all").textContent = "Release notes and every file";

    const byOs = { windows: [], debian: [], arch: [] };
    relse.assets.forEach((a) => { const k = classify(a.name); if (k) byOs[k].push(a); });
    Object.keys(byOs).forEach((k) => {
      const box = $(`[data-files="${k}"]`);
      box.textContent = "";
      if (!byOs[k].length) { box.append(Object.assign(document.createElement("span"), { className: "dl-pending", textContent: "Not in this release" })); return; }
      byOs[k].forEach((a) => {
        const link = document.createElement("a");
        link.className = "dl-file"; link.href = a.browser_download_url;
        link.append(Object.assign(document.createElement("span"), { textContent: a.name }), Object.assign(document.createElement("small"), { textContent: bytes(a.size) }));
        box.appendChild(link);
      });
    });
    const sums = relse.assets.find((a) => /sha256sums/i.test(a.name));
    if (sums) {
      const extra = $("#dl-extra");
      extra.insertBefore(Object.assign(document.createElement("a"), { className: "btn btn-ghost", href: sums.browser_download_url, textContent: "SHA256SUMS" }), extra.children[1]);
    }
    const mine = byOs[os];
    if (mine && mine[0]) {
      hero.href = mine[0].browser_download_url;
      const t = $(".btn-text", hero);
      t.textContent = `Download for ${OS_NAME[os]} `;
      t.append(Object.assign(document.createElement("small"), { textContent: relse.tag_name }));
    }
  }).catch(() => {
    $("#release-summary").textContent = "Couldn't reach GitHub just now. Every release is listed on the releases page.";
    setStat("release", "—");
  });

  /* ---------------- Screenshot thumbnails ---------------- */
  const CAPTIONS = {
    "operate-dark": ["Operate, Midnight", "Heard stations, a connected chat with SIM1 and the QSO record."],
    "station-home": ["Station home", "The frequency dial, band buttons, latest broadcasts, CQ, broadcast and beacon cards, and the heard list."],
    "operate-light": ["Operate, Daylight", "A connected chat with the chat list and the filled-in QSO record."],
    "qso-card": ["QSO record", "Frequency, band, RST, name, QTH and notes for the session."],
    "logbook": ["Logbook", "A draft record for SIM1, ready for ADIF export."],
    "settings-station": ["Settings · Station", "Station information and what is shared with other stations."],
    "settings-rig": ["Settings · Rig", "The rigctld address and a link test with every step passing."],
  };
  const ORDER = Object.keys(CAPTIONS);
  const FALLBACK = ORDER.map((k) => ({ name: k + ".png", url: RAW + "design/screenshots/" + k + ".png" }));
  const titleCase = (s) => s.replace(/[-_]+/g, " ").replace(/\b\w/g, (c) => c.toUpperCase());
  let shots = [];

  const renderThumbs = (files) => {
    const ul = $("#thumbs");
    ul.textContent = "";
    shots = files
      .filter((f) => /\.(png|jpe?g|webp|gif)$/i.test(f.name))
      .map((f) => {
        const key = f.name.replace(/\.[^.]+$/, "");
        const [title, text] = CAPTIONS[key] || [titleCase(key), ""];
        return { key, title, text, url: f.url };
      })
      .sort((a, b) => {
        const ia = ORDER.indexOf(a.key), ib = ORDER.indexOf(b.key);
        return (ia < 0 ? 99 : ia) - (ib < 0 ? 99 : ib) || a.key.localeCompare(b.key);
      });
    shots.forEach((s, i) => {
      const li = document.createElement("li");
      li.className = "reveal";
      const btn = document.createElement("button");
      btn.type = "button"; btn.className = "thumb";
      btn.setAttribute("aria-label", `Enlarge screenshot ${i + 1} of ${shots.length}: ${s.title}`);
      const frame = document.createElement("span"); frame.className = "thumb-img" + (s.key === "qso-card" ? " tall" : "");
      const img = document.createElement("img");
      img.src = s.url; img.alt = ""; img.loading = "lazy"; img.decoding = "async";
      frame.appendChild(img);
      const cap = document.createElement("span"); cap.className = "thumb-cap";
      cap.appendChild(Object.assign(document.createElement("strong"), { textContent: s.title }));
      btn.append(frame, cap);
      btn.addEventListener("click", () => openLightbox(i));
      li.appendChild(btn);
      ul.appendChild(li);
    });
    observeReveals(ul);
  };
  gh("/contents/design/screenshots").then((files) => {
    const list = files.filter((f) => f.type === "file").map((f) => ({ name: f.name, url: f.download_url || RAW + f.path }));
    renderThumbs(list.length ? list : FALLBACK);
  }).catch(() => renderThumbs(FALLBACK));

  /* Lightbox. */
  const lb = $("#lightbox");
  const lbImg = $("img", lb);
  const lbCap = $("figcaption", lb);
  let lbIndex = 0, lbOpener = null;
  const showShot = (i) => {
    lbIndex = (i + shots.length) % shots.length;
    const s = shots[lbIndex];
    lbImg.src = s.url; lbImg.alt = s.title + (s.text ? ". " + s.text : "");
    lbCap.textContent = `${s.title}${s.text ? " · " + s.text : ""}  (${lbIndex + 1}/${shots.length})`;
    lbImg.style.animation = "none"; void lbImg.offsetWidth; lbImg.style.animation = "";
  };
  function openLightbox(i) {
    lbOpener = document.activeElement;
    showShot(i);
    if (typeof lb.showModal === "function") lb.showModal(); else window.open(shots[i].url, "_blank", "noopener");
  }
  $(".prev", lb).addEventListener("click", () => showShot(lbIndex - 1));
  $(".next", lb).addEventListener("click", () => showShot(lbIndex + 1));
  lb.addEventListener("keydown", (e) => {
    if (e.key === "ArrowLeft") showShot(lbIndex - 1);
    if (e.key === "ArrowRight") showShot(lbIndex + 1);
  });
  lb.addEventListener("click", (e) => { if (e.target === lb) lb.close(); });
  lb.addEventListener("close", () => { if (lbOpener) lbOpener.focus({ preventScroll: true }); });

  /* ---------------- Theme compare slider ---------------- */
  (() => {
    const c = $("#compare");
    if (!c) return;
    const input = $("input", c);
    const set = (v) => { c.style.setProperty("--pos", v + "%"); input.setAttribute("aria-valuetext", `${v}% Midnight`); };
    input.addEventListener("input", () => set(input.value));
    new IntersectionObserver(([e], o) => {
      if (!e.isIntersecting) return;
      o.disconnect();
      if (reduced) return;
      const t0 = performance.now();
      const anim = (now) => {
        const p = Math.min(1, (now - t0) / 2200);
        const v = Math.round(50 + Math.sin(p * Math.PI * 2) * 30 * (1 - p));
        input.value = v; set(v);
        if (p < 1 && document.activeElement !== input) requestAnimationFrame(anim);
      };
      requestAnimationFrame(anim);
    }, { threshold: 0.5 }).observe(c);
  })();

  try {
    console.log("%c73 de MercuryChat", "font: 700 16px system-ui; color: #75d8e8");
    console.log("Source: https://github.com/" + REPO);
  } catch (e) {}
})();
