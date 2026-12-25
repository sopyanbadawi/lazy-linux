'use strict';

const tauriCore = window.__TAURI__ && window.__TAURI__.core;
const invoke = tauriCore && typeof tauriCore.invoke === 'function'
  ? function (command, args) { return tauriCore.invoke(command, args); }
  : function () { return Promise.reject(new Error('Jembatan Tauri tidak tersedia. Jalankan Layzee melalui Tauri.')); };

function byId(id) {
  return document.getElementById(id);
}

function clearElement(element) {
  while (element.firstChild) {
    element.removeChild(element.firstChild);
  }
}

function clamp(value, minimum, maximum) {
  return Math.min(maximum, Math.max(minimum, value));
}

function pad2(value) {
  return String(value).padStart(2, '0');
}

function truncate(text, maximum) {
  if (text.length <= maximum) {
    return text;
  }
  return text.slice(0, Math.max(0, maximum - 1)) + '…';
}

function errorMessage(error) {
  if (error === null || error === undefined) {
    return 'Terjadi kesalahan yang tidak diketahui.';
  }
  if (typeof error === 'string') {
    return error;
  }
  if (typeof error === 'object' && error.message) {
    return String(error.message);
  }
  return String(error);
}

const state = {
  expanded: false,
  activeTab: 'home',
  settings: null,
  tasks: null,
  screen: null,
  media: null,
  volume: {
    volume: 50,
    muted: false,
    available: false,
    debounceTimer: null,
    target: null,
    inFlight: false
  }
};

let toastTimer = null;
let lastResizeInvoke = 0;
let resizeFrame = 0;
let lastWindowWidth = 0;
let lastWindowHeight = 0;

function showToast(title, detail, kind) {
  const toast = byId('toast');
  const titleEl = byId('toastTitle');
  const detailEl = byId('toastDetail');
  if (toastTimer !== null) {
    clearTimeout(toastTimer);
    toastTimer = null;
  }
  titleEl.textContent = title || '';
  detailEl.textContent = detail || '';
  detailEl.hidden = !detail;
  toast.dataset.kind = kind === 'error' ? 'error' : 'info';
  toast.hidden = false;
  byId('island').classList.add('has-toast');
  scheduleWindowSync();
  toastTimer = setTimeout(function () {
    toast.hidden = true;
    byId('island').classList.remove('has-toast');
    toastTimer = null;
    scheduleWindowSync();
  }, kind === 'error' ? 5200 : 3800);
}

function syncWindowSize() {
  resizeFrame = 0;
  let width;
  let height;
  if (state.expanded) {
    width = 564;
    height = 460;
  } else {
    const rect = byId('island').getBoundingClientRect();
    width = Math.max(180, Math.ceil(rect.width) + 2);
    height = Math.max(36, Math.ceil(rect.height) + 2);
  }
  if (Math.abs(width - lastWindowWidth) < 1 && Math.abs(height - lastWindowHeight) < 1) {
    return;
  }
  if (performance.now() - lastResizeInvoke < 16) {
    return;
  }
  lastWindowWidth = width;
  lastWindowHeight = height;
  lastResizeInvoke = performance.now();
  invoke('resize_notch', { width: width, height: height }).catch(function (error) {
    console.error('resize_notch', error);
    lastResizeInvoke = 0;
  });
}

function scheduleWindowSync() {
  if (resizeFrame) {
    return;
  }
  resizeFrame = requestAnimationFrame(syncWindowSize);
}

function startWindowObserver() {
  if (typeof ResizeObserver === 'function') {
    const observer = new ResizeObserver(function () {
      scheduleWindowSync();
    });
    observer.observe(byId('island'));
  }
  window.addEventListener('resize', scheduleWindowSync);
  scheduleWindowSync();
}

function updateClock() {
  const now = new Date();
  const time = pad2(now.getHours()) + ':' + pad2(now.getMinutes());
  byId('pillClock').textContent = time;
  byId('homeClock').textContent = time;
  const hour = now.getHours();
  let greeting = 'Selamat malam';
  if (hour >= 4 && hour < 11) {
    greeting = 'Selamat pagi';
  } else if (hour >= 11 && hour < 15) {
    greeting = 'Selamat siang';
  } else if (hour >= 15 && hour < 18) {
    greeting = 'Selamat sore';
  }
  byId('homeGreet').textContent = greeting;
  let dateText = '';
  try {
    dateText = new Intl.DateTimeFormat('id-ID', {
      weekday: 'long',
      day: 'numeric',
      month: 'long',
      year: 'numeric'
    }).format(now);
  } catch (error) {
    dateText = now.toDateString();
  }
  byId('homeDate').textContent = dateText;
}

function todayKey(date) {
  const value = date || new Date();
  return value.getFullYear() + '-' + pad2(value.getMonth() + 1) + '-' + pad2(value.getDate());
}

function formatMmSs(totalSeconds) {
  const seconds = Math.max(0, Math.ceil(totalSeconds));
  return pad2(Math.floor(seconds / 60)) + ':' + pad2(seconds % 60);
}

const FOCUS_STORAGE_KEY = 'layzee_focus_v2';
const focusState = {
  mode: 'focus',
  focusMinutes: 25,
  breakMinutes: 5,
  remainingMs: 25 * 60000,
  endAt: null,
  running: false,
  focusCount: 0,
  breakCount: 0,
  date: todayKey()
};

function currentFocusDurationMs() {
  return (focusState.mode === 'focus' ? focusState.focusMinutes : focusState.breakMinutes) * 60000;
}

function saveFocusState() {
  try {
    localStorage.setItem(FOCUS_STORAGE_KEY, JSON.stringify({
      mode: focusState.mode,
      focusMinutes: focusState.focusMinutes,
      breakMinutes: focusState.breakMinutes,
      remainingMs: focusState.remainingMs,
      endAt: focusState.endAt,
      running: focusState.running,
      focusCount: focusState.focusCount,
      breakCount: focusState.breakCount,
      date: focusState.date
    }));
  } catch (error) {
    console.error('focus storage', error);
  }
}

function loadFocusState() {
  const today = todayKey();
  focusState.date = today;
  let saved = null;
  try {
    const raw = localStorage.getItem(FOCUS_STORAGE_KEY);
    if (raw) {
      saved = JSON.parse(raw);
    }
  } catch (error) {
    saved = null;
  }
  if (!saved || typeof saved !== 'object') {
    return;
  }
  if (saved.date === today) {
    if (saved.mode === 'focus' || saved.mode === 'break') {
      focusState.mode = saved.mode;
    }
    if (Number.isFinite(saved.focusMinutes)) {
      focusState.focusMinutes = clamp(Math.round(saved.focusMinutes), 1, 120);
    }
    if (Number.isFinite(saved.breakMinutes)) {
      focusState.breakMinutes = clamp(Math.round(saved.breakMinutes), 1, 120);
    }
    if (Number.isFinite(saved.focusCount) && saved.focusCount >= 0) {
      focusState.focusCount = Math.floor(saved.focusCount);
    }
    if (Number.isFinite(saved.breakCount) && saved.breakCount >= 0) {
      focusState.breakCount = Math.floor(saved.breakCount);
    }
    const duration = currentFocusDurationMs();
    if (saved.running === true && Number.isFinite(saved.endAt)) {
      focusState.running = true;
      focusState.endAt = saved.endAt;
      focusState.remainingMs = Math.max(0, saved.endAt - Date.now());
    } else {
      focusState.running = false;
      focusState.endAt = null;
      focusState.remainingMs = Number.isFinite(saved.remainingMs)
        ? clamp(saved.remainingMs, 0, duration)
        : duration;
    }
  } else {
    focusState.running = false;
    focusState.endAt = null;
    focusState.remainingMs = currentFocusDurationMs();
  }
}

function renderFocus() {
  const durationMs = currentFocusDurationMs();
  const remainingMs = focusState.running
    ? Math.max(0, focusState.endAt - Date.now())
    : Math.max(0, focusState.remainingMs);
  const timeText = formatMmSs(remainingMs / 1000);
  const modeLabel = focusState.mode === 'focus' ? 'Fokus' : 'Istirahat';
  const currentMinutes = focusState.mode === 'focus' ? focusState.focusMinutes : focusState.breakMinutes;
  const running = focusState.running;

  byId('focusTime').textContent = timeText;
  byId('focusModeLabel').textContent = modeLabel;
  byId('focusRing').classList.toggle('break', focusState.mode === 'break');
  byId('focusDuration').textContent = currentMinutes + ' menit';
  byId('focusModeFocus').classList.toggle('active', focusState.mode === 'focus');
  byId('focusModeBreak').classList.toggle('active', focusState.mode === 'break');
  byId('focusModeFocus').setAttribute('aria-pressed', focusState.mode === 'focus' ? 'true' : 'false');
  byId('focusModeBreak').setAttribute('aria-pressed', focusState.mode === 'break' ? 'true' : 'false');
  byId('focusModeFocus').disabled = running;
  byId('focusModeBreak').disabled = running;
  byId('focusPlus').disabled = running || currentMinutes >= 120;
  byId('focusMinus').disabled = running || currentMinutes <= 1;
  byId('focusStart').textContent = running
    ? 'Jeda'
    : (remainingMs > 0 && remainingMs < durationMs ? 'Lanjutkan' : 'Mulai');
  byId('focusCount').textContent = 'Fokus ' + focusState.focusCount + ' · Istirahat ' + focusState.breakCount;

  const homeTitle = byId('homeFocusTitle');
  const homeSub = byId('homeFocusSub');
  if (running) {
    homeTitle.textContent = modeLabel + ' ' + timeText;
    homeSub.textContent = currentMinutes + ' menit berjalan';
  } else {
    homeTitle.textContent = focusState.mode === 'focus' ? 'Mulai sesi fokus' : 'Mulai istirahat';
    homeSub.textContent = focusState.mode === 'focus'
      ? currentMinutes + ' menit · ' + focusState.focusCount + ' fokus hari ini'
      : currentMinutes + ' menit · ' + focusState.breakCount + ' istirahat hari ini';
  }
}

function updateStatus() {
  let status = 'Siap';
  if (focusState.running) {
    const remaining = Math.max(0, focusState.endAt - Date.now());
    status = (focusState.mode === 'focus' ? 'Fokus ' : 'Istirahat ') + formatMmSs(remaining / 1000);
  } else if (noise.sounds.size > 0) {
    status = noise.sounds.size + ' derau aktif';
  }
  byId('pillStatus').textContent = status;
  byId('brandStatus').textContent = status;
}

function toggleFocusTimer() {
  if (focusState.running) {
    focusState.remainingMs = Math.max(0, focusState.endAt - Date.now());
    focusState.running = false;
    focusState.endAt = null;
  } else {
    let remaining = focusState.remainingMs;
    if (!(remaining > 0)) {
      remaining = currentFocusDurationMs();
    }
    focusState.remainingMs = remaining;
    focusState.endAt = Date.now() + remaining;
    focusState.running = true;
  }
  saveFocusState();
  renderFocus();
  updateStatus();
}

function resetFocusTimer() {
  focusState.running = false;
  focusState.endAt = null;
  focusState.remainingMs = currentFocusDurationMs();
  saveFocusState();
  renderFocus();
  updateStatus();
}

function adjustFocus(delta) {
  if (focusState.running) {
    return;
  }
  if (focusState.mode === 'focus') {
    focusState.focusMinutes = clamp(focusState.focusMinutes + delta, 1, 120);
  } else {
    focusState.breakMinutes = clamp(focusState.breakMinutes + delta, 1, 120);
  }
  focusState.remainingMs = currentFocusDurationMs();
  focusState.endAt = null;
  saveFocusState();
  renderFocus();
  updateStatus();
}

function setFocusMode(mode) {
  if (focusState.running || focusState.mode === mode) {
    return;
  }
  focusState.mode = mode;
  focusState.remainingMs = currentFocusDurationMs();
  focusState.endAt = null;
  saveFocusState();
  renderFocus();
  updateStatus();
}

function completeFocusSession() {
  const finishedMode = focusState.mode;
  focusState.running = false;
  focusState.endAt = null;
  focusState.remainingMs = currentFocusDurationMs();
  if (focusState.date !== todayKey()) {
    focusState.date = todayKey();
    focusState.focusCount = 0;
    focusState.breakCount = 0;
  }
  if (finishedMode === 'focus') {
    focusState.focusCount += 1;
  } else {
    focusState.breakCount += 1;
  }
  saveFocusState();
  renderFocus();
  updateStatus();
  const title = finishedMode === 'focus' ? 'Sesi fokus selesai' : 'Istirahat selesai';
  const detail = finishedMode === 'focus'
    ? 'Istirahat sejenak sebelum sesi berikutnya.'
    : 'Siap untuk sesi fokus berikutnya.';
  showToast(title, detail, 'info');
  invoke('notify_user', { title: 'Layzee: ' + title, body: detail }).catch(function () {});
}

function focusTick() {
  const today = todayKey();
  if (focusState.date !== today) {
    focusState.date = today;
    focusState.focusCount = 0;
    focusState.breakCount = 0;
    saveFocusState();
    renderFocus();
    updateStatus();
  }
  if (!focusState.running) {
    return;
  }
  const remaining = focusState.endAt - Date.now();
  if (remaining <= 0) {
    focusState.remainingMs = 0;
    renderFocus();
    completeFocusSession();
    return;
  }
  focusState.remainingMs = remaining;
  renderFocus();
  updateStatus();
}

const NOISE_VOLUME_KEY = 'layzee_noise_volume_v2';
const noise = {
  ctx: null,
  master: null,
  sounds: new Map(),
  volume: 30
};

function noiseMasterGainValue(volume) {
  return (clamp(volume, 0, 100) / 100) * 0.45;
}

function setNoiseError(message) {
  const element = byId('noiseError');
  if (!message) {
    element.hidden = true;
    element.textContent = '';
    return;
  }
  element.textContent = message;
  element.hidden = false;
}

function loadNoiseVolume() {
  try {
    const raw = localStorage.getItem(NOISE_VOLUME_KEY);
    if (raw !== null) {
      const value = Number(raw);
      if (Number.isFinite(value)) {
        noise.volume = clamp(Math.round(value), 0, 100);
      }
    }
  } catch (error) {
    console.error('noise storage', error);
  }
  byId('noiseVolume').value = String(noise.volume);
  byId('noiseVolumeValue').textContent = noise.volume + '%';
}

function createNoiseBuffer(ctx, type) {
  const length = Math.max(1, Math.floor(ctx.sampleRate * 2));
  const buffer = ctx.createBuffer(1, length, ctx.sampleRate);
  const data = buffer.getChannelData(0);
  let b0 = 0;
  let b1 = 0;
  let b2 = 0;
  let b3 = 0;
  let b4 = 0;
  let b5 = 0;
  let b6 = 0;
  let last = 0;
  let sum = 0;
  for (let index = 0; index < length; index += 1) {
    const white = Math.random() * 2 - 1;
    let sample;
    if (type === 'pink') {
      b0 = 0.99886 * b0 + white * 0.0555179;
      b1 = 0.99332 * b1 + white * 0.0750759;
      b2 = 0.969 * b2 + white * 0.153852;
      b3 = 0.8665 * b3 + white * 0.3104856;
      b4 = 0.55 * b4 + white * 0.5329522;
      b5 = -0.7616 * b5 - white * 0.016898;
      sample = (b0 + b1 + b2 + b3 + b4 + b5 + b6 + white * 0.5362) * 0.11;
      b6 = white * 0.115926;
    } else if (type === 'brown') {
      last = (last + 0.02 * white) / 1.02;
      sample = last * 3.5;
    } else if (type === 'blue') {
      const previous = last;
      last = white;
      sample = (white - previous) * 0.5;
    } else {
      sample = white;
    }
    data[index] = sample;
    sum += sample;
  }
  const mean = sum / length;
  let peak = 0;
  for (let index = 0; index < length; index += 1) {
    data[index] -= mean;
    const magnitude = Math.abs(data[index]);
    if (magnitude > peak) {
      peak = magnitude;
    }
  }
  if (peak > 0) {
    const scale = 0.8 / peak;
    for (let index = 0; index < length; index += 1) {
      data[index] *= scale;
    }
  }
  return buffer;
}

function ensureNoiseContext() {
  if (noise.ctx) {
    return noise.ctx;
  }
  const AudioCtor = window.AudioContext || window.webkitAudioContext;
  if (!AudioCtor) {
    throw new Error('Web Audio API tidak tersedia di jendela ini.');
  }
  const ctx = new AudioCtor();
  const master = ctx.createGain();
  master.gain.value = noiseMasterGainValue(noise.volume);
  const limiter = ctx.createDynamicsCompressor();
  limiter.threshold.value = -14;
  limiter.knee.value = 18;
  limiter.ratio.value = 12;
  limiter.attack.value = 0.003;
  limiter.release.value = 0.25;
  master.connect(limiter);
  limiter.connect(ctx.destination);
  noise.ctx = ctx;
  noise.master = master;
  return ctx;
}

function setNoiseMasterGain() {
  if (!noise.ctx || !noise.master) {
    return;
  }
  const now = noise.ctx.currentTime;
  const target = noiseMasterGainValue(noise.volume);
  try {
    noise.master.gain.cancelScheduledValues(now);
    noise.master.gain.setTargetAtTime(target, now, 0.04);
  } catch (error) {
    noise.master.gain.value = target;
  }
}

function updateNoiseUi() {
  const cards = document.querySelectorAll('.noise-card');
  cards.forEach(function (card) {
    const active = noise.sounds.has(card.dataset.noise);
    card.classList.toggle('active', active);
    card.setAttribute('aria-pressed', active ? 'true' : 'false');
  });
  byId('noiseStopAll').disabled = noise.sounds.size === 0;
  byId('noiseStatus').textContent = noise.sounds.size === 0
    ? 'Tidak ada aktif'
    : noise.sounds.size + ' aktif';
}

function startNoise(name) {
  const ctx = ensureNoiseContext();
  if (ctx.state === 'suspended') {
    const resumeResult = ctx.resume();
    if (resumeResult && typeof resumeResult.catch === 'function') {
      resumeResult.catch(function () {});
    }
  }
  const source = ctx.createBufferSource();
  source.buffer = createNoiseBuffer(ctx, name);
  source.loop = true;
  const filter = ctx.createBiquadFilter();
  if (name === 'brown') {
    filter.type = 'highpass';
    filter.frequency.value = 35;
    filter.Q.value = 0.7;
  } else if (name === 'blue') {
    filter.type = 'lowpass';
    filter.frequency.value = 9000;
    filter.Q.value = 0.5;
  } else {
    filter.type = 'lowpass';
    filter.frequency.value = 14000;
    filter.Q.value = 0.5;
  }
  const gain = ctx.createGain();
  const now = ctx.currentTime;
  gain.gain.setValueAtTime(0.0001, now);
  gain.gain.exponentialRampToValueAtTime(0.35, now + 0.25);
  source.connect(filter);
  filter.connect(gain);
  gain.connect(noise.master);
  source.start(now);
  const entry = { source: source, gain: gain, filter: filter };
  noise.sounds.set(name, entry);
  source.onended = function () {
    if (noise.sounds.get(name) === entry) {
      noise.sounds.delete(name);
      updateNoiseUi();
      updateStatus();
    }
    try {
      source.disconnect();
      filter.disconnect();
      gain.disconnect();
    } catch (error) {
      console.error(error);
    }
  };
  updateNoiseUi();
  updateStatus();
}

function stopNoise(name) {
  const entry = noise.sounds.get(name);
  if (!entry || !noise.ctx) {
    return;
  }
  noise.sounds.delete(name);
  const now = noise.ctx.currentTime;
  try {
    entry.gain.gain.cancelScheduledValues(now);
    entry.gain.gain.setTargetAtTime(0.0001, now, 0.04);
  } catch (error) {
    entry.gain.gain.value = 0;
  }
  try {
    entry.source.stop(now + 0.25);
  } catch (error) {
    console.error(error);
  }
  updateNoiseUi();
  updateStatus();
}

function stopAllNoise() {
  Array.from(noise.sounds.keys()).forEach(function (name) {
    stopNoise(name);
  });
}

function toggleNoise(name) {
  try {
    if (noise.sounds.has(name)) {
      stopNoise(name);
    } else {
      startNoise(name);
    }
    setNoiseError('');
  } catch (error) {
    setNoiseError(errorMessage(error));
  }
}

const mediaState = {
  busy: false,
  timer: null
};

function mediaStatusLabel(status) {
  const normalized = String(status || '').toLowerCase();
  if (normalized === 'playing') {
    return 'Sedang diputar';
  }
  if (normalized === 'paused') {
    return 'Dijeda';
  }
  if (normalized === 'stopped') {
    return 'Berhenti';
  }
  return status ? String(status) : 'Tidak tersedia';
}

function updateMediaDisabled() {
  const available = Boolean(state.media && state.media.available);
  const disabled = !available || mediaState.busy;
  byId('mediaPrev').disabled = disabled;
  byId('mediaPlay').disabled = disabled;
  byId('mediaNext').disabled = disabled;
}

function renderMedia(media) {
  state.media = media;
  const available = Boolean(media && media.available);
  const title = media && media.title ? String(media.title) : 'Tidak diketahui';
  const artist = media && media.artist ? String(media.artist) : '';
  const status = media && media.status ? String(media.status) : '';
  const playing = status.toLowerCase() === 'playing';
  const titleEl = byId('mediaTitle');
  const artistEl = byId('mediaArtist');
  titleEl.textContent = title;
  titleEl.title = title;
  artistEl.textContent = artist;
  artistEl.title = artist;
  byId('mediaStatus').textContent = mediaStatusLabel(status);
  byId('mediaPlay').textContent = playing ? 'Jeda' : 'Putar';
  byId('mediaPlay').setAttribute('aria-label', playing ? 'Jeda pemutar media' : 'Putar pemutar media');
  byId('mediaHint').textContent = available
    ? 'Kontrol pemutar melalui playerctl (MPRIS).'
    : (artist || 'Pasang playerctl untuk kontrol media MPRIS.');
  updateMediaDisabled();
}

async function refreshMedia() {
  try {
    const media = await invoke('get_media');
    renderMedia(media);
  } catch (error) {
    renderMedia({
      available: false,
      title: 'Gagal membaca media',
      artist: errorMessage(error),
      status: 'Galat'
    });
  }
}

async function controlMedia(action) {
  if (mediaState.busy) {
    return;
  }
  mediaState.busy = true;
  updateMediaDisabled();
  try {
    const media = await invoke('control_media', { action: action });
    renderMedia(media);
  } catch (error) {
    showToast('Kontrol media gagal', errorMessage(error), 'error');
  } finally {
    mediaState.busy = false;
    updateMediaDisabled();
  }
}

function stopMediaPolling() {
  if (mediaState.timer !== null) {
    clearInterval(mediaState.timer);
    mediaState.timer = null;
  }
}

function startMediaPolling() {
  stopMediaPolling();
  refreshMedia();
  refreshVolume();
  mediaState.timer = setInterval(function () {
    if (state.activeTab === 'media' && !document.hidden) {
      refreshMedia();
    }
  }, 2500);
}

function setVolumeError(message) {
  const element = byId('volumeError');
  if (!message) {
    element.hidden = true;
    element.textContent = '';
    return;
  }
  element.textContent = message;
  element.hidden = false;
}

function renderVolume(volumeState, available) {
  const slider = byId('volumeSlider');
  const muteButton = byId('muteBtn');
  const label = byId('volumeValue');
  if (!available || !volumeState) {
    state.volume.available = false;
    slider.disabled = true;
    muteButton.disabled = true;
    label.textContent = '—';
    return;
  }
  const level = clamp(Math.round(Number(volumeState.volume) || 0), 0, 100);
  state.volume.available = true;
  state.volume.volume = level;
  state.volume.muted = Boolean(volumeState.muted);
  slider.value = String(level);
  slider.disabled = false;
  slider.setAttribute('aria-valuetext', level + ' persen');
  muteButton.disabled = false;
  muteButton.textContent = state.volume.muted ? 'Bunyikan' : 'Bisukan';
  muteButton.setAttribute('aria-pressed', state.volume.muted ? 'true' : 'false');
  label.textContent = level + '%' + (state.volume.muted ? ' · bisu' : '');
}

async function refreshVolume(preserveError) {
  try {
    const result = await invoke('get_audio_output');
    if (!preserveError) {
      setVolumeError('');
    }
    renderVolume(result, true);
  } catch (error) {
    if (!preserveError) {
      setVolumeError(errorMessage(error));
    }
    renderVolume(null, false);
  }
}

async function flushVolumeQueue() {
  if (state.volume.inFlight) {
    return;
  }
  state.volume.inFlight = true;
  try {
    while (state.volume.target !== null) {
      const target = state.volume.target;
      state.volume.target = null;
      try {
        const result = await invoke('set_audio_volume', { pct: target });
        setVolumeError('');
        renderVolume(result, true);
      } catch (error) {
        state.volume.target = null;
        setVolumeError(errorMessage(error));
        await refreshVolume(true);
        break;
      }
    }
  } finally {
    state.volume.inFlight = false;
  }
}

function queueVolume(value) {
  state.volume.target = clamp(Math.round(value), 0, 100);
  if (!state.volume.inFlight) {
    flushVolumeQueue();
  }
}

function setTaskError(message) {
  const element = byId('taskError');
  if (!message) {
    element.hidden = true;
    element.textContent = '';
    return;
  }
  element.textContent = message;
  element.hidden = false;
}

function renderTasks(summary) {
  state.tasks = summary;
  const items = Array.isArray(summary && summary.items) ? summary.items : [];
  const openCount = Number(summary && summary.open_count) || 0;
  const doneCount = Number(summary && summary.done_count) || 0;
  byId('taskSummary').textContent = items.length === 0
    ? 'Belum ada tugas'
    : doneCount + ' selesai · ' + openCount + ' terbuka';
  byId('clearDoneBtn').disabled = doneCount === 0;
  const list = byId('taskList');
  clearElement(list);
  byId('taskEmpty').hidden = items.length !== 0;

  items.forEach(function (task) {
    const item = document.createElement('li');
    item.className = 'task-item' + (task.done ? ' done' : '');
    const label = document.createElement('label');
    label.className = 'task-main';
    const checkbox = document.createElement('input');
    const checkboxId = 'task-check-' + task.id;
    checkbox.type = 'checkbox';
    checkbox.id = checkboxId;
    checkbox.checked = Boolean(task.done);
    checkbox.addEventListener('change', function () {
      handleToggleTask(task, checkbox);
    });
    label.htmlFor = checkboxId;
    const text = document.createElement('span');
    text.className = 'task-text';
    text.textContent = String(task.text || '');
    label.appendChild(checkbox);
    label.appendChild(text);
    if (task.due_time) {
      const due = document.createElement('span');
      due.className = 'task-time';
      due.textContent = String(task.due_time);
      due.setAttribute('aria-label', 'Waktu ' + task.due_time);
      label.appendChild(due);
    }
    const deleteButton = document.createElement('button');
    deleteButton.type = 'button';
    deleteButton.className = 'task-delete';
    deleteButton.textContent = 'Hapus';
    deleteButton.setAttribute('aria-label', 'Hapus tugas: ' + truncate(String(task.text || ''), 70));
    deleteButton.addEventListener('click', function () {
      handleDeleteTask(task, deleteButton);
    });
    item.appendChild(label);
    item.appendChild(deleteButton);
    list.appendChild(item);
  });

  const openTasks = items.filter(function (task) { return !task.done; });
  const homeTitle = byId('homeTaskTitle');
  const homeSub = byId('homeTaskSub');
  if (openTasks.length > 0) {
    const next = openTasks[0];
    homeTitle.textContent = String(next.text || '');
    homeTitle.title = String(next.text || '');
    let subtitle = openCount + ' tugas terbuka';
    if (next.due_time) {
      subtitle += ' · ' + next.due_time;
    }
    homeSub.textContent = subtitle;
  } else if (items.length > 0) {
    homeTitle.textContent = 'Semua tugas selesai';
    homeTitle.title = '';
    homeSub.textContent = doneCount + ' tugas selesai';
  } else {
    homeTitle.textContent = 'Belum ada tugas';
    homeTitle.title = '';
    homeSub.textContent = 'Tambahkan lewat tab Tugas';
  }
}

async function handleToggleTask(task, checkbox) {
  checkbox.disabled = true;
  try {
    const summary = await invoke('toggle_task', { id: task.id });
    setTaskError('');
    renderTasks(summary);
  } catch (error) {
    checkbox.checked = !checkbox.checked;
    checkbox.disabled = false;
    setTaskError(errorMessage(error));
  }
}

async function handleDeleteTask(task, button) {
  button.disabled = true;
  try {
    const summary = await invoke('delete_task', { id: task.id });
    setTaskError('');
    renderTasks(summary);
  } catch (error) {
    button.disabled = false;
    setTaskError(errorMessage(error));
  }
}

async function refreshTasks(silent) {
  try {
    const summary = await invoke('list_tasks');
    setTaskError('');
    renderTasks(summary);
  } catch (error) {
    if (silent) {
      console.error('list_tasks', error);
    } else {
      setTaskError(errorMessage(error));
    }
  }
}

async function submitTask(event) {
  event.preventDefault();
  const textInput = byId('taskText');
  const timeInput = byId('taskTime');
  const submitButton = byId('taskSubmit');
  const text = textInput.value.trim();
  const due = timeInput.value.trim();
  if (!text) {
    setTaskError('Tulis tugas terlebih dahulu.');
    textInput.focus();
    return;
  }
  submitButton.disabled = true;
  try {
    const summary = await invoke('create_task', { text: text, dueTime: due || null });
    setTaskError('');
    renderTasks(summary);
    textInput.value = '';
    timeInput.value = '';
    textInput.focus();
  } catch (error) {
    setTaskError(errorMessage(error));
  } finally {
    submitButton.disabled = false;
  }
}

async function clearCompletedTasks() {
  if (!state.tasks || !state.tasks.done_count) {
    return;
  }
  const count = state.tasks.done_count;
  if (!window.confirm('Hapus ' + count + ' tugas yang sudah selesai?')) {
    return;
  }
  const button = byId('clearDoneBtn');
  button.disabled = true;
  try {
    const summary = await invoke('clear_completed_tasks');
    setTaskError('');
    renderTasks(summary);
    showToast('Tugas dibersihkan', count + ' tugas selesai dihapus.');
  } catch (error) {
    button.disabled = false;
    setTaskError(errorMessage(error));
  }
}

const SHELF_STORAGE_KEY = 'layzee_shelf_v2';
const SHELF_LIMIT = 30;
const SHELF_MAX_LENGTH = 4000;
let shelfItems = [];

function setShelfError(message) {
  const element = byId('shelfError');
  if (!message) {
    element.hidden = true;
    element.textContent = '';
    return;
  }
  element.textContent = message;
  element.hidden = false;
}

function loadShelf() {
  try {
    const raw = localStorage.getItem(SHELF_STORAGE_KEY);
    if (!raw) {
      return [];
    }
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed)) {
      return [];
    }
    const result = [];
    const seen = new Set();
    parsed.forEach(function (item) {
      if (typeof item !== 'string' || result.length >= SHELF_LIMIT) {
        return;
      }
      const text = item.trim();
      if (!text || text.length > SHELF_MAX_LENGTH || seen.has(text)) {
        return;
      }
      seen.add(text);
      result.push(text);
    });
    return result;
  } catch (error) {
    return [];
  }
}

function saveShelf(next) {
  try {
    localStorage.setItem(SHELF_STORAGE_KEY, JSON.stringify(next));
    shelfItems = next;
    return true;
  } catch (error) {
    setShelfError('Gagal menyimpan ke penyimpanan lokal. Ruang mungkin penuh.');
    return false;
  }
}

async function copyShelfItem(text, button) {
  button.disabled = true;
  try {
    await invoke('copy_to_clipboard', { text: text });
    setShelfError('');
    showToast('Disalin ke papan klip', truncate(text, 90));
  } catch (error) {
    setShelfError(errorMessage(error));
  } finally {
    button.disabled = false;
  }
}

function deleteShelfItem(index) {
  const next = shelfItems.slice(0, index).concat(shelfItems.slice(index + 1));
  if (saveShelf(next)) {
    setShelfError('');
    renderShelf();
  }
}

function renderShelf() {
  const grid = byId('shelfGrid');
  clearElement(grid);
  byId('shelfClear').disabled = shelfItems.length === 0;
  byId('shelfEmpty').hidden = shelfItems.length !== 0;
  shelfItems.forEach(function (text, index) {
    const item = document.createElement('li');
    item.className = 'shelf-card';
    const paragraph = document.createElement('p');
    paragraph.className = 'shelf-text';
    paragraph.textContent = text;
    paragraph.title = text;
    const actions = document.createElement('div');
    actions.className = 'shelf-card-actions';
    const copyButton = document.createElement('button');
    copyButton.type = 'button';
    copyButton.className = 'btn small';
    copyButton.textContent = 'Salin';
    copyButton.setAttribute('aria-label', 'Salin klip: ' + truncate(text, 48));
    copyButton.addEventListener('click', function () {
      copyShelfItem(text, copyButton);
    });
    const deleteButton = document.createElement('button');
    deleteButton.type = 'button';
    deleteButton.className = 'btn small danger';
    deleteButton.textContent = 'Hapus';
    deleteButton.setAttribute('aria-label', 'Hapus klip: ' + truncate(text, 48));
    deleteButton.addEventListener('click', function () {
      deleteShelfItem(index);
    });
    actions.appendChild(copyButton);
    actions.appendChild(deleteButton);
    item.appendChild(paragraph);
    item.appendChild(actions);
    grid.appendChild(item);
  });
}

async function addShelfFromClipboard() {
  const button = byId('shelfAdd');
  button.disabled = true;
  try {
    const raw = await invoke('get_clipboard_text');
    const text = String(raw || '').trim();
    if (!text) {
      setShelfError('Papan klip tidak berisi teks.');
      return;
    }
    if (text.length > SHELF_MAX_LENGTH) {
      setShelfError('Teks terlalu panjang (maksimal ' + SHELF_MAX_LENGTH + ' karakter).');
      return;
    }
    if (shelfItems.indexOf(text) !== -1) {
      setShelfError('');
      showToast('Sudah tersimpan', 'Teks yang sama sudah ada di Klip.');
      return;
    }
    if (shelfItems.length >= SHELF_LIMIT) {
      setShelfError('Maksimal ' + SHELF_LIMIT + ' klip. Hapus beberapa terlebih dahulu.');
      return;
    }
    if (saveShelf([text].concat(shelfItems))) {
      setShelfError('');
      renderShelf();
      showToast('Klip ditambahkan', truncate(text, 80));
    }
  } catch (error) {
    setShelfError(errorMessage(error));
  } finally {
    button.disabled = false;
  }
}

function clearShelf() {
  if (shelfItems.length === 0) {
    return;
  }
  if (!window.confirm('Hapus semua klip dari perangkat ini?')) {
    return;
  }
  if (saveShelf([])) {
    setShelfError('');
    renderShelf();
    showToast('Klip dihapus', 'Semua klip lokal telah dihapus.');
  }
}

function formatDuration(seconds) {
  const value = Math.max(0, Number(seconds) || 0);
  if (value === 0) {
    return '0 mnt';
  }
  if (value < 60) {
    return '<1 mnt';
  }
  const totalMinutes = Math.floor(value / 60);
  const hours = Math.floor(totalMinutes / 60);
  const minutes = totalMinutes % 60;
  return hours > 0 ? hours + ' j ' + minutes + ' mnt' : totalMinutes + ' mnt';
}

function setScreenError(message) {
  const element = byId('screenError');
  if (!message) {
    element.hidden = true;
    element.textContent = '';
    return;
  }
  element.textContent = message;
  element.hidden = false;
}

function renderScreenHome() {
  const summary = state.screen;
  const trackingOn = !state.settings || state.settings.screen_tracking !== false;
  byId('homeScreenTitle').textContent = summary ? formatDuration(summary.today_secs) : '—';
  let subtitle = 'Belum ada data';
  if (!trackingOn) {
    subtitle = 'Pelacakan nonaktif';
  } else if (summary && summary.most_used_app && summary.most_used_app !== '—') {
    subtitle = 'Paling sering: ' + summary.most_used_app;
  }
  byId('homeScreenSub').textContent = subtitle;
}

function renderScreenTracking() {
  const enabled = !state.settings || state.settings.screen_tracking !== false;
  byId('screenTracking').checked = enabled;
  renderScreenHome();
}

function renderScreen(summary) {
  state.screen = summary;
  const most = summary.most_used_app || '—';
  byId('screenToday').textContent = formatDuration(summary.today_secs);
  const mostEl = byId('screenMost');
  mostEl.textContent = most;
  mostEl.title = most;
  byId('screenMostSub').textContent = most === '—'
    ? 'Belum ada data'
    : formatDuration(summary.most_used_secs);
  byId('screenAvg').textContent = formatDuration(summary.avg_7d_secs);
  byId('screenPeak').textContent = summary.peak_hour || '—';
  renderScreenHome();
}

async function refreshScreenTime(silent) {
  try {
    const summary = await invoke('get_screen_time');
    setScreenError('');
    renderScreen(summary);
  } catch (error) {
    if (silent) {
      console.error('get_screen_time', error);
    } else {
      setScreenError(errorMessage(error));
    }
  }
}

async function loadSettingsState() {
  try {
    const settings = await invoke('get_settings');
    state.settings = settings && typeof settings === 'object' ? settings : null;
  } catch (error) {
    console.error('get_settings', error);
    state.settings = null;
  }
  renderScreenTracking();
}

async function toggleScreenTracking(event) {
  const checkbox = event.target;
  const desired = checkbox.checked;
  const previous = !desired;
  checkbox.disabled = true;
  try {
    if (!state.settings) {
      state.settings = await invoke('get_settings');
    }
    const next = Object.assign({}, state.settings, { screen_tracking: desired });
    await invoke('update_settings', { newSettings: next });
    state.settings = next;
    setScreenError('');
    renderScreenHome();
    showToast(
      desired ? 'Pelacakan screen time aktif' : 'Pelacakan screen time nonaktif',
      desired ? 'Screen time dicatat saat sesi X11 aktif.' : 'Screen time tidak akan dicatat.'
    );
  } catch (error) {
    checkbox.checked = previous;
    setScreenError(errorMessage(error));
  } finally {
    checkbox.disabled = false;
  }
}

async function clearScreenData() {
  if (!window.confirm('Hapus semua data screen time di perangkat ini?')) {
    return;
  }
  const button = byId('screenClear');
  button.disabled = true;
  try {
    const summary = await invoke('clear_screen_time');
    setScreenError('');
    renderScreen(summary);
    showToast('Data layar dihapus', 'Riwayat screen time lokal telah dikosongkan.');
  } catch (error) {
    setScreenError(errorMessage(error));
  } finally {
    button.disabled = false;
  }
}

function setDiagOutput(text) {
  byId('diagOutput').textContent = text;
}

function renderDependencies(dependencies) {
  const list = byId('depList');
  clearElement(list);
  if (!Array.isArray(dependencies) || dependencies.length === 0) {
    const item = document.createElement('li');
    item.className = 'dep-item';
    item.textContent = 'Tidak ada data dependensi.';
    list.appendChild(item);
    return;
  }
  dependencies.forEach(function (dependency) {
    const available = Boolean(dependency.available);
    const name = dependency.name || dependency.command || 'Tanpa nama';
    const detail = dependency.detail || '';
    const item = document.createElement('li');
    item.className = 'dep-item';
    item.title = (dependency.command || '') + ': ' + detail;
    item.setAttribute('aria-label', name + ': ' + (available ? 'siap' : 'tidak tersedia') + '. ' + detail);
    const nameEl = document.createElement('span');
    nameEl.className = 'dep-name';
    nameEl.textContent = name;
    const info = document.createElement('span');
    info.className = 'dep-info';
    info.appendChild(nameEl);
    if (detail) {
      const detailEl = document.createElement('span');
      detailEl.className = 'dep-detail';
      detailEl.textContent = detail;
      info.appendChild(detailEl);
    }
    const stateEl = document.createElement('span');
    stateEl.className = 'dep-state ' + (available ? 'ok' : 'missing');
    stateEl.textContent = available ? 'Siap' : 'Tidak ada';
    item.appendChild(info);
    item.appendChild(stateEl);
    list.appendChild(item);
  });
}

async function refreshDependencies() {
  const button = byId('depsRefresh');
  const list = byId('depList');
  button.disabled = true;
  clearElement(list);
  const loading = document.createElement('li');
  loading.className = 'dep-item';
  loading.textContent = 'Memeriksa dependensi…';
  list.appendChild(loading);
  try {
    const dependencies = await invoke('check_dependencies');
    renderDependencies(dependencies);
  } catch (error) {
    clearElement(list);
    const item = document.createElement('li');
    item.className = 'dep-item';
    item.textContent = 'Gagal memeriksa: ' + errorMessage(error);
    list.appendChild(item);
  } finally {
    button.disabled = false;
  }
}

async function runEngineDiagnostic() {
  setDiagOutput('Menjalankan uji engine mode stub…');
  const result = await invoke('test_engine_pipeline');
  setDiagOutput([
    'Status: ' + (result.ok ? 'berhasil' : 'gagal'),
    'Backend: ' + (result.backend || '—'),
    'Keluaran uji: ' + (result.transcript || '—'),
    'Catatan: ' + (result.note || '—')
  ].join('\n'));
  showToast('Uji engine selesai', 'Mode stub: tidak ada transkripsi nyata.');
}

async function runNotificationDiagnostic() {
  setDiagOutput('Mengirim notifikasi uji…');
  await invoke('notify_user', {
    title: 'Uji notifikasi Layzee',
    body: 'Notifikasi desktop Layzee berfungsi.'
  });
  setDiagOutput('Notifikasi dikirim. Periksa pusat notifikasi desktop Anda.');
  showToast('Notifikasi dikirim', 'Uji notifikasi dikirim ke desktop.');
}

async function runMicDiagnostic() {
  setDiagOutput('Memeriksa perangkat input…');
  const devices = await invoke('list_audio_devices');
  if (!Array.isArray(devices) || devices.length === 0) {
    setDiagOutput('Tidak ada perangkat input yang terdeteksi.');
    return;
  }
  setDiagOutput('Perangkat input (' + devices.length + '):\n- ' + devices.join('\n- '));
}

async function runLazyshotDiagnostic() {
  setDiagOutput('Menjalankan Lazyshot…');
  const message = await invoke('launch_lazyshot');
  setDiagOutput(String(message));
  showToast('Lazyshot', String(message));
}

async function runRecenterDiagnostic() {
  await invoke('recenter_notch');
  setDiagOutput('Jendela dipusatkan di monitor tempat kursor berada.');
}

async function withDiagnostic(buttonId, action) {
  const button = byId(buttonId);
  button.disabled = true;
  try {
    await action();
  } catch (error) {
    setDiagOutput('Gagal: ' + errorMessage(error));
    showToast('Diagnostik gagal', errorMessage(error), 'error');
  } finally {
    button.disabled = false;
  }
}

const tabButtons = Array.from(document.querySelectorAll('.tab-btn'));
const panelElements = Array.from(document.querySelectorAll('.panel'));

function activateTab(tab, focusTab) {
  const button = tabButtons.find(function (item) {
    return item.dataset.tab === tab;
  });
  if (!button) {
    return;
  }
  const previous = state.activeTab;
  state.activeTab = tab;
  tabButtons.forEach(function (item) {
    const active = item === button;
    item.classList.toggle('active', active);
    item.setAttribute('aria-selected', active ? 'true' : 'false');
    item.tabIndex = active ? 0 : -1;
  });
  panelElements.forEach(function (panel) {
    panel.hidden = panel.dataset.panel !== tab;
  });
  if (focusTab) {
    button.focus();
  }
  if (previous === 'media' && tab !== 'media') {
    stopMediaPolling();
  }
  if (tab === 'home') {
    refreshTasks(true);
    refreshScreenTime(true);
  } else if (tab === 'media') {
    startMediaPolling();
  } else if (tab === 'tasks') {
    refreshTasks(false);
  } else if (tab === 'screen') {
    refreshScreenTime(false);
  } else if (tab === 'settings') {
    refreshDependencies();
  }
  scheduleWindowSync();
}

function setExpanded(expanded) {
  const next = Boolean(expanded);
  if (state.expanded === next) {
    return;
  }
  state.expanded = next;
  byId('expandedView').hidden = !next;
  byId('pillView').hidden = next;
  byId('expandBtn').setAttribute('aria-expanded', next ? 'true' : 'false');
  byId('island').classList.toggle('expanded', next);
  if (next) {
    activateTab(state.activeTab, false);
    const activeTabButton = tabButtons.find(function (item) {
      return item.dataset.tab === state.activeTab;
    });
    if (activeTabButton) {
      activeTabButton.focus();
    }
  } else {
    stopMediaPolling();
    byId('expandBtn').focus();
  }
  scheduleWindowSync();
}

async function requestQuit() {
  if (!window.confirm('Keluar dari Layzee?')) {
    return;
  }
  try {
    await invoke('quit_app');
  } catch (error) {
    showToast('Gagal keluar', errorMessage(error), 'error');
  }
}

function attachEventListeners() {
  let hoverCollapseTimer = null;
  const islandEl = byId('island');

  islandEl.addEventListener('mouseenter', function () {
    if (hoverCollapseTimer) {
      clearTimeout(hoverCollapseTimer);
      hoverCollapseTimer = null;
    }
    if (!state.expanded) {
      setExpanded(true);
    }
  });

  islandEl.addEventListener('mouseleave', function () {
    if (hoverCollapseTimer) {
      clearTimeout(hoverCollapseTimer);
    }
    hoverCollapseTimer = setTimeout(function () {
      if (state.expanded) {
        setExpanded(false);
      }
    }, 300);
  });

  window.addEventListener('blur', function () {
    if (state.expanded) {
      setExpanded(false);
    }
  });

  byId('expandBtn').addEventListener('click', function () {
    if (hoverCollapseTimer) {
      clearTimeout(hoverCollapseTimer);
      hoverCollapseTimer = null;
    }
    setExpanded(true);
  });
  byId('collapseBtn').addEventListener('click', function () {
    if (hoverCollapseTimer) {
      clearTimeout(hoverCollapseTimer);
      hoverCollapseTimer = null;
    }
    setExpanded(false);
  });
  byId('quitBtn').addEventListener('click', requestQuit);
  byId('settingsQuit').addEventListener('click', requestQuit);

  document.addEventListener('keydown', function (event) {
    if (event.key === 'Escape' && state.expanded) {
      event.preventDefault();
      setExpanded(false);
    }
  });

  tabButtons.forEach(function (button) {
    button.addEventListener('click', function () {
      activateTab(button.dataset.tab, false);
    });
  });

  const tabbar = document.querySelector('.tabbar');
  tabbar.addEventListener('keydown', function (event) {
    const current = tabButtons.indexOf(document.activeElement);
    if (current === -1) {
      return;
    }
    let next = current;
    if (event.key === 'ArrowRight') {
      next = (current + 1) % tabButtons.length;
    } else if (event.key === 'ArrowLeft') {
      next = (current - 1 + tabButtons.length) % tabButtons.length;
    } else if (event.key === 'Home') {
      next = 0;
    } else if (event.key === 'End') {
      next = tabButtons.length - 1;
    } else {
      return;
    }
    event.preventDefault();
    activateTab(tabButtons[next].dataset.tab, true);
  });

  byId('cardFocus').addEventListener('click', function () {
    activateTab('focus', true);
  });
  byId('cardTasks').addEventListener('click', function () {
    activateTab('tasks', true);
  });
  byId('cardScreen').addEventListener('click', function () {
    activateTab('screen', true);
  });

  byId('mediaPrev').addEventListener('click', function () {
    controlMedia('previous');
  });
  byId('mediaPlay').addEventListener('click', function () {
    controlMedia('play-pause');
  });
  byId('mediaNext').addEventListener('click', function () {
    controlMedia('next');
  });

  byId('volumeSlider').addEventListener('input', function (event) {
    const value = clamp(Number(event.target.value) || 0, 0, 100);
    byId('volumeValue').textContent = value + '%';
    event.target.setAttribute('aria-valuetext', value + ' persen');
    if (state.volume.debounceTimer !== null) {
      clearTimeout(state.volume.debounceTimer);
    }
    state.volume.debounceTimer = setTimeout(function () {
      state.volume.debounceTimer = null;
      queueVolume(value);
    }, 140);
  });
  byId('volumeSlider').addEventListener('change', function (event) {
    if (state.volume.debounceTimer !== null) {
      clearTimeout(state.volume.debounceTimer);
      state.volume.debounceTimer = null;
    }
    queueVolume(Number(event.target.value));
  });
  byId('muteBtn').addEventListener('click', async function () {
    const button = byId('muteBtn');
    button.disabled = true;
    try {
      const result = await invoke('toggle_audio_mute');
      setVolumeError('');
      renderVolume(result, true);
    } catch (error) {
      const message = errorMessage(error);
      setVolumeError(message);
      await refreshVolume(true);
      setVolumeError(message);
    } finally {
      button.disabled = !state.volume.available;
    }
  });

  document.querySelectorAll('.noise-card').forEach(function (card) {
    card.addEventListener('click', function () {
      toggleNoise(card.dataset.noise);
    });
  });
  byId('noiseVolume').addEventListener('input', function (event) {
    const value = clamp(Number(event.target.value) || 0, 0, 100);
    noise.volume = value;
    byId('noiseVolumeValue').textContent = value + '%';
    try {
      localStorage.setItem(NOISE_VOLUME_KEY, String(value));
    } catch (error) {
      console.error('noise storage', error);
    }
    setNoiseMasterGain();
  });
  byId('noiseStopAll').addEventListener('click', stopAllNoise);

  byId('focusStart').addEventListener('click', toggleFocusTimer);
  byId('focusReset').addEventListener('click', resetFocusTimer);
  byId('focusPlus').addEventListener('click', function () {
    adjustFocus(1);
  });
  byId('focusMinus').addEventListener('click', function () {
    adjustFocus(-1);
  });
  byId('focusModeFocus').addEventListener('click', function () {
    setFocusMode('focus');
  });
  byId('focusModeBreak').addEventListener('click', function () {
    setFocusMode('break');
  });

  byId('taskForm').addEventListener('submit', submitTask);
  byId('clearDoneBtn').addEventListener('click', clearCompletedTasks);

  byId('shelfAdd').addEventListener('click', addShelfFromClipboard);
  byId('shelfClear').addEventListener('click', clearShelf);

  byId('screenTracking').addEventListener('change', toggleScreenTracking);
  byId('screenClear').addEventListener('click', clearScreenData);

  byId('depsRefresh').addEventListener('click', refreshDependencies);
  byId('diagEngine').addEventListener('click', function () {
    withDiagnostic('diagEngine', runEngineDiagnostic);
  });
  byId('diagNotify').addEventListener('click', function () {
    withDiagnostic('diagNotify', runNotificationDiagnostic);
  });
  byId('diagMic').addEventListener('click', function () {
    withDiagnostic('diagMic', runMicDiagnostic);
  });
  byId('diagLazyshot').addEventListener('click', function () {
    withDiagnostic('diagLazyshot', runLazyshotDiagnostic);
  });
  byId('diagRecenter').addEventListener('click', function () {
    withDiagnostic('diagRecenter', runRecenterDiagnostic);
  });
}

function initialize() {
  attachEventListeners();
  loadFocusState();
  loadNoiseVolume();
  shelfItems = loadShelf();
  renderShelf();
  updateClock();
  renderFocus();
  updateNoiseUi();
  updateStatus();
  loadSettingsState();
  startWindowObserver();
  activateTab('home', false);
  focusTick();
  setInterval(focusTick, 250);
  setInterval(updateClock, 1000);
}

initialize();
