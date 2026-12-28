(() => {
  const hud = document.getElementById('hud-card');
  const toggleBtn = document.getElementById('sim-toggle');
  const btnLabel = document.getElementById('sim-btn-label');
  const warnBtn = document.getElementById('sim-warn-toggle');
  const stateBadge = document.getElementById('sim-state-badge');
  const autoPasteCheckbox = document.getElementById('sim-autopaste');
  const targetLabel = document.getElementById('sim-target-label');
  const modePill = document.getElementById('sim-mode-pill');
  const bars = Array.from(document.querySelectorAll('#wave-bars span'));
  const timerEl = document.getElementById('sim-timer');
  const warnEl = document.getElementById('sim-warn');
  const outputEl = document.getElementById('sim-output');

  const weights = [0.28, 0.52, 0.78, 1.0, 0.72, 1.0, 0.78, 0.52, 0.28];
  const samples = [
    '“GnomeASR captured 16 kHz PCM in RAM, transcribed via Gemini Transcribe 1 Smart mode, and delivered it over Wayland!”',
    '«Привет! Полностью офлайн на Local TinyASR — ноль запросов в облако, пунктуация, абзацы и автовыгрузка из RAM.»',
    '«Привіт! Натискаєш Super + Z на будь-якій розкладці, а при потребі в один клік переганяєш звук із RAM через Whisper Turbo чи Gemini Smart.»'
  ];

  let active = false;
  let warnMode = false;
  let sampleIdx = 0;
  let ticks = 0;
  let timer = null;

  function syncDeliveryLabels() {
    const autoPaste = autoPasteCheckbox?.checked ?? true;
    if (targetLabel) {
      targetLabel.textContent = autoPaste
        ? 'Focused Window · GNOME Helper / Portal'
        : 'Clipboard · GNOME Helper / Portal';
    }
    if (modePill) {
      modePill.textContent = autoPaste ? 'Auto (Ctrl+V / Terminal)' : 'Clipboard only';
    }
  }

  function renderBars(phase) {
    bars.forEach((bar, i) => {
      if (!active) {
        bar.style.height = `${10 + weights[i] * 10}px`;
        return;
      }
      const ripple = 0.35 + 0.65 * Math.abs(Math.sin(phase + i * 0.65));
      const h = Math.round(10 + 48 * weights[i] * ripple);
      bar.style.height = `${h}px`;
    });
  }

  function updateHudClasses() {
    hud.classList.toggle('recording', active);
    hud.classList.toggle('warning', active && warnMode);
    warnEl.hidden = !(active && warnMode);
    if (stateBadge) {
      if (!active) {
        stateBadge.textContent = 'Idle';
      } else if (warnMode) {
        stateBadge.textContent = 'Auto-stop <30s';
      } else {
        stateBadge.textContent = 'Recording';
      }
    }
  }

  autoPasteCheckbox?.addEventListener('change', syncDeliveryLabels);

  toggleBtn?.addEventListener('click', () => {
    if (!active) {
      active = true;
      ticks = 0;
      btnLabel.textContent = 'Stop & Transcribe';
      outputEl.textContent = 'Streaming 16 kHz mono s16le into RAM…';
      updateHudClasses();
      timer = window.setInterval(() => {
        ticks += 1;
        const secs = Math.floor(ticks / 12);
        const m = String(Math.floor(secs / 60)).padStart(2, '0');
        const s = String(secs % 60).padStart(2, '0');
        timerEl.textContent = `${m}:${s}`;
        renderBars(ticks * 0.35);
      }, 80);
    } else {
      active = false;
      window.clearInterval(timer);
      timer = null;
      btnLabel.textContent = 'Start Dictation';
      renderBars(0);
      updateHudClasses();
      const text = samples[sampleIdx % samples.length];
      const autoPaste = autoPasteCheckbox?.checked ?? true;
      outputEl.textContent = autoPaste
        ? text
        : `Copied to Wayland clipboard (press Ctrl+V): ${text}`;
      sampleIdx += 1;
    }
  });

  warnBtn?.addEventListener('click', () => {
    warnMode = !warnMode;
    if (!active) {
      toggleBtn.click();
    } else {
      updateHudClasses();
    }
  });

  syncDeliveryLabels();
  renderBars(0);

  // Install tabs
  const tabs = document.querySelectorAll('.tab');
  tabs.forEach((tab) => {
    tab.addEventListener('click', () => {
      tabs.forEach((t) => {
        t.classList.remove('active');
        t.setAttribute('aria-selected', 'false');
      });
      tab.classList.add('active');
      tab.setAttribute('aria-selected', 'true');
      const target = tab.getAttribute('data-tab');
      document.querySelectorAll('.code-panel').forEach((panel) => {
        const show = panel.id === `tab-${target}`;
        panel.hidden = !show;
        panel.classList.toggle('active', show);
      });
    });
  });

  // Copy buttons
  document.querySelectorAll('.copy-btn').forEach((btn) => {
    btn.addEventListener('click', async () => {
      const targetId = btn.getAttribute('data-copy');
      const text = document.getElementById(targetId)?.textContent || '';
      try {
        await navigator.clipboard.writeText(text);
        btn.textContent = 'Copied!';
        window.setTimeout(() => { btn.textContent = 'Copy'; }, 1500);
      } catch {
        btn.textContent = 'Select & Copy';
      }
    });
  });
})();
