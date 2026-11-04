'use strict';

const $ = (sel, root = document) => root.querySelector(sel);
const $$ = (sel, root = document) => [...root.querySelectorAll(sel)];

const COSMETICS_DIR = '../cosmetics';
const RUNE_SVG = '<svg class="rune-icon" viewBox="0 0 16 16" aria-hidden="true"><path d="M8 1 14 8 8 15 2 8Z M8 4.5v7 M8 7l2.2-2.2 M8 9.5 5.8 7.3" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round"/></svg>';

const numberFmt = new Intl.NumberFormat('ru-RU');
const dateFmt = new Intl.DateTimeFormat('ru-RU', { day: 'numeric', month: 'long' });
const formatDate = (iso) => dateFmt.format(new Date(iso));

function escapeHtml(s) {
  return String(s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
}

function plural(n, one, few, many) {
  const m10 = n % 10, m100 = n % 100;
  if (m10 === 1 && m100 !== 11) return one;
  if (m10 >= 2 && m10 <= 4 && (m100 < 12 || m100 > 14)) return few;
  return many;
}

/* ---------- Сохранённое состояние (пока только локально) ---------- */

const STORE_KEY = 'alegacy-launcher';

const store = {
  installPath: null,
  installed: false,
  version: null,
  latestVersion: '1.0.4',
  wallet: 2350,
  owned: ['cat'],
  embers: true,
};

function loadStore() {
  try {
    Object.assign(store, JSON.parse(localStorage.getItem(STORE_KEY) || '{}'));
  } catch {
    // повреждённые данные просто игнорируем
  }
}

function saveStore() {
  localStorage.setItem(STORE_KEY, JSON.stringify(store));
}

/* ---------- Навигация ---------- */

function showPage(name) {
  document.body.dataset.page = name;
  $$('.page').forEach((p) => { p.hidden = p.dataset.page !== name; });
  $$('.nav-link').forEach((b) => {
    if (b.dataset.target === name) b.setAttribute('aria-current', 'page');
    else b.removeAttribute('aria-current');
  });
}

document.addEventListener('click', (e) => {
  const target = e.target.closest('[data-target]');
  if (target) showPage(target.dataset.target);
});

/* ---------- Окно ---------- */

$('#wc-min').addEventListener('click', () => window.launcher.minimize());
$('#wc-max').addEventListener('click', () => window.launcher.toggleMaximize());
$('#wc-close').addEventListener('click', () => window.launcher.close());
$('.titlebar').addEventListener('dblclick', (e) => {
  if (!e.target.closest('button')) window.launcher.toggleMaximize();
});

/* ---------- Искры ---------- */

function spawnEmbers() {
  const host = $('.embers');
  const frag = document.createDocumentFragment();
  for (let i = 0; i < 28; i++) {
    const s = document.createElement('span');
    s.className = 'ember';
    s.style.left = `${Math.random() * 100}%`;
    s.style.setProperty('--size', `${1.5 + Math.random() * 2.5}px`);
    s.style.setProperty('--dur', `${9 + Math.random() * 12}s`);
    s.style.setProperty('--delay', `${-Math.random() * 20}s`);
    s.style.setProperty('--drift', `${-60 + Math.random() * 120}px`);
    s.style.setProperty('--alpha', `${0.35 + Math.random() * 0.6}`);
    frag.append(s);
  }
  host.append(frag);
}

function applyEmbers() {
  document.body.classList.toggle('no-embers', !store.embers);
  $('#embers').checked = store.embers;
}

$('#embers').addEventListener('change', (e) => {
  store.embers = e.target.checked;
  saveStore();
  applyEmbers();
});

/* ---------- Уведомления и подтверждения ---------- */

let toastTimer;
function toast(text) {
  const el = $('#toast');
  el.textContent = text;
  el.classList.add('show');
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => el.classList.remove('show'), 3200);
}

function confirmAction({ title, text, ok }) {
  const dlg = $('#confirm-modal');
  $('#confirm-title').textContent = title;
  $('#confirm-text').textContent = text;
  $('#confirm-ok').textContent = ok;
  dlg.returnValue = '';
  dlg.showModal();
  return new Promise((resolve) => {
    dlg.addEventListener('close', () => resolve(dlg.returnValue === 'ok'), { once: true });
  });
}

/* ---------- Новости ---------- */

let newsFilter = 'all';
let currentNewsId = window.NEWS[0].id;

function renderHomeNews() {
  $('#home-news-list').innerHTML = window.NEWS.slice(0, 3).map((n) => `
    <li class="home-news-item">
      <button data-news="${n.id}">
        <span class="meta">${formatDate(n.date)}, ${escapeHtml(n.tag.toLowerCase())}</span>
        <span class="title">${escapeHtml(n.title)}</span>
      </button>
    </li>`).join('');
}

function renderNewsFilters() {
  const tags = ['all', ...new Set(window.NEWS.map((n) => n.tag))];
  $('#news-filters').innerHTML = tags.map((t) => `
    <button class="chip" data-tag="${escapeHtml(t)}" aria-pressed="${t === newsFilter}">${t === 'all' ? 'Все' : escapeHtml(t)}</button>`).join('');
}

function renderNewsList() {
  const items = window.NEWS.filter((n) => newsFilter === 'all' || n.tag === newsFilter);
  $('#news-list').innerHTML = items.map((n) => `
    <li class="news-item">
      <button data-news="${n.id}" aria-current="${n.id === currentNewsId}">
        <span class="meta"><span>${formatDate(n.date)}</span><span class="tag">${escapeHtml(n.tag)}</span></span>
        <span class="title">${escapeHtml(n.title)}</span>
      </button>
    </li>`).join('');
}

function renderArticle() {
  const n = window.NEWS.find((x) => x.id === currentNewsId);
  const el = $('#news-article');
  if (!n) {
    el.innerHTML = '<p class="news-empty">Выберите новость в списке слева.</p>';
    return;
  }
  el.innerHTML = `
    <div class="meta"><span>${formatDate(n.date)}</span><span class="tag">${escapeHtml(n.tag)}</span></div>
    <h2>${escapeHtml(n.title)}</h2>
    <p class="lede">${escapeHtml(n.summary)}</p>
    ${n.body.map((p) => `<p>${escapeHtml(p)}</p>`).join('')}`;
  el.scrollTop = 0;
}

function openNews(id) {
  currentNewsId = id;
  const n = window.NEWS.find((x) => x.id === id);
  if (newsFilter !== 'all' && n.tag !== newsFilter) {
    newsFilter = 'all';
    renderNewsFilters();
  }
  renderNewsList();
  renderArticle();
  showPage('news');
}

document.addEventListener('click', (e) => {
  const btn = e.target.closest('[data-news]');
  if (btn) openNews(btn.dataset.news);
});

$('#news-filters').addEventListener('click', (e) => {
  const chip = e.target.closest('[data-tag]');
  if (!chip) return;
  newsFilter = chip.dataset.tag;
  renderNewsFilters();
  renderNewsList();
});

/* ---------- Косметика ---------- */

let shopFilter = 'all';
let shopSort = 'rarity';
let selectedCosmeticId = window.COSMETICS[0].id;

const stillSrc = (id) => `${COSMETICS_DIR}/posters/${id}.png`;
const animSrc = (id) => `${COSMETICS_DIR}/${id}.gif`;

function sortedCosmetics() {
  const list = window.COSMETICS.filter((c) => shopFilter === 'all' || c.category === shopFilter);
  const R = window.RARITIES;
  const sorters = {
    rarity: (a, b) => R[b.rarity].order - R[a.rarity].order || b.price - a.price,
    'price-asc': (a, b) => a.price - b.price,
    'price-desc': (a, b) => b.price - a.price,
    name: (a, b) => a.name.localeCompare(b.name, 'ru'),
  };
  return list.sort(sorters[shopSort]);
}

function renderShopFilters() {
  const cats = [['all', 'Все'], ...Object.entries(window.CATEGORIES)];
  $('#shop-filters').innerHTML = cats.map(([key, label]) => `
    <button class="chip" data-cat="${key}" aria-pressed="${key === shopFilter}">${label}</button>`).join('');
}

function renderShopGrid() {
  $('#shop-grid').innerHTML = sortedCosmetics().map((c) => {
    const owned = store.owned.includes(c.id);
    return `
      <button class="card" data-cosmetic="${c.id}" data-rarity="${c.rarity}" aria-pressed="${c.id === selectedCosmeticId}">
        <div class="card-art">
          <img class="still" src="${stillSrc(c.id)}" alt="" loading="lazy">
          <img class="anim" src="${animSrc(c.id)}" alt="" loading="lazy">
        </div>
        <span class="card-name">${escapeHtml(c.name)}</span>
        <span class="card-foot">
          <span class="card-rarity">${window.RARITIES[c.rarity].name}</span>
          ${owned ? '<span class="owned-badge">Есть</span>' : `<span class="price">${RUNE_SVG}${numberFmt.format(c.price)}</span>`}
        </span>
      </button>`;
  }).join('');
}

function renderShopDetail() {
  const c = window.COSMETICS.find((x) => x.id === selectedCosmeticId);
  const el = $('#shop-detail');
  el.dataset.rarity = c.rarity;
  const owned = store.owned.includes(c.id);
  const short = c.price - store.wallet;

  let action;
  if (owned) action = '<button class="btn btn-ghost" disabled>Уже в коллекции</button>';
  else if (short > 0) action = `<button class="btn btn-primary" disabled>Не хватает ${numberFmt.format(short)} ${plural(short, 'руны', 'рун', 'рун')}</button>`;
  else action = `<button class="btn btn-primary" id="buy-btn">Купить за ${numberFmt.format(c.price)} ${plural(c.price, 'руну', 'руны', 'рун')}</button>`;

  el.innerHTML = `
    <div class="detail-stage"><img src="${animSrc(c.id)}" alt="${escapeHtml(c.name)}"></div>
    <div class="detail-body">
      <div class="detail-rarity">${window.RARITIES[c.rarity].name} спутник</div>
      <h2>${escapeHtml(c.name)}</h2>
      <p class="detail-text">${escapeHtml(c.text)}</p>
      <p class="detail-cat">${window.CATEGORIES[c.category]}</p>
      ${action}
    </div>`;
}

function renderWallet() {
  $('#wallet-amount').textContent = numberFmt.format(store.wallet);
}

$('#shop-filters').addEventListener('click', (e) => {
  const chip = e.target.closest('[data-cat]');
  if (!chip) return;
  shopFilter = chip.dataset.cat;
  renderShopFilters();
  renderShopGrid();
});

$('#shop-sort').addEventListener('change', (e) => {
  shopSort = e.target.value;
  renderShopGrid();
});

$('#shop-grid').addEventListener('click', (e) => {
  const card = e.target.closest('[data-cosmetic]');
  if (!card) return;
  selectedCosmeticId = card.dataset.cosmetic;
  $$('.card', $('#shop-grid')).forEach((c) => c.setAttribute('aria-pressed', c === card));
  renderShopDetail();
});

$('#shop-detail').addEventListener('click', (e) => {
  if (!e.target.closest('#buy-btn')) return;
  const c = window.COSMETICS.find((x) => x.id === selectedCosmeticId);
  $('#buy-img').src = animSrc(c.id);
  $('#buy-title').textContent = `Купить «${c.name}»?`;
  $('#buy-text').textContent = `С баланса спишется ${numberFmt.format(c.price)} ${plural(c.price, 'руна', 'руны', 'рун')}. Спутник появится у персонажа при следующем входе в игру.`;
  $('#buy-confirm').textContent = `Купить за ${numberFmt.format(c.price)}`;
  $('#buy-modal').returnValue = '';
  $('#buy-modal').showModal();
});

$('#buy-modal').addEventListener('close', () => {
  if ($('#buy-modal').returnValue !== 'buy') return;
  const c = window.COSMETICS.find((x) => x.id === selectedCosmeticId);
  store.wallet -= c.price;
  store.owned.push(c.id);
  saveStore();
  renderWallet();
  renderShopGrid();
  renderShopDetail();
  toast(`«${c.name}» теперь в вашей коллекции`);
});

/* ---------- Клиент игры: установка, обновление, запуск ---------- */
// Загрузка пока имитируется таймером.

const INSTALL_SIZE_MB = 2400;
const UPDATE_SIZE_MB = 180;

const client = {
  state: 'missing', // missing | ready | outdated | downloading | verifying | running
  task: null,       // { kind, total, done, paused, timer }
};

function deriveIdleState() {
  if (!store.installed) return 'missing';
  return store.version === store.latestVersion ? 'ready' : 'outdated';
}

function formatMb(mb) {
  return mb >= 1000
    ? `${(mb / 1000).toLocaleString('ru-RU', { maximumFractionDigits: 1, minimumFractionDigits: 1 })} ГБ`
    : `${Math.round(mb)} МБ`;
}

function renderDock() {
  const btn = $('#play-btn');
  const label = $('#play-label');
  const info = $('#dock-info');
  const progress = $('#dock-progress');
  const pause = $('#dock-pause');
  const t = client.task;

  const busy = client.state === 'downloading' || client.state === 'verifying';
  info.hidden = busy;
  progress.hidden = !busy;
  pause.hidden = client.state !== 'downloading';
  btn.dataset.state = busy ? 'busy' : client.state === 'running' ? 'running' : 'idle';
  $('#play-fill').style.width = '0%';

  const pathHtml = `${escapeHtml(store.installPath || '')}`;

  switch (client.state) {
    case 'missing':
      label.textContent = 'Установить';
      $('#dock-info-label').textContent = 'Игра ещё не установлена';
      $('#dock-info-value').innerHTML = `${formatMb(INSTALL_SIZE_MB)}, папку можно выбрать при установке`;
      break;
    case 'ready':
      label.textContent = 'Играть';
      $('#dock-info-label').textContent = `Версия ${store.version}`;
      $('#dock-info-value').innerHTML = `${pathHtml}`;
      break;
    case 'outdated':
      label.textContent = 'Обновить';
      $('#dock-info-label').textContent = `Доступна версия ${store.latestVersion}`;
      $('#dock-info-value').innerHTML = `Обновление весит ${formatMb(UPDATE_SIZE_MB)} <button class="link-btn" data-news="patch-104">Что нового</button>`;
      break;
    case 'running':
      label.textContent = 'Игра запущена';
      $('#dock-info-label').textContent = `Версия ${store.version}`;
      $('#dock-info-value').textContent = 'Хорошей охоты';
      break;
    case 'downloading':
    case 'verifying': {
      const pct = Math.min(100, (t.done / t.total) * 100);
      label.textContent = `${Math.floor(pct)}%`;
      $('#play-fill').style.width = `${pct}%`;
      $('#progress-fill').style.width = `${pct}%`;
      if (client.state === 'verifying') {
        $('#progress-label').textContent = 'Проверка файлов';
        $('#progress-meta').textContent = `${Math.round(t.done)} из ${t.total} файлов`;
      } else {
        $('#progress-label').textContent = t.paused
          ? 'Загрузка приостановлена'
          : t.kind === 'install' ? 'Скачиваем игру' : `Скачиваем обновление ${store.latestVersion}`;
        const left = (t.total - t.done) / (t.speed || 1);
        $('#progress-meta').textContent = t.paused
          ? `${formatMb(t.done)} из ${formatMb(t.total)}`
          : `${formatMb(t.done)} из ${formatMb(t.total)}, ${t.speed.toFixed(1).replace('.', ',')} МБ/с, осталось ${formatEta(left)}`;
      }
      pause.setAttribute('aria-label', t.paused ? 'Продолжить' : 'Пауза');
      pause.innerHTML = t.paused
        ? '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M5 3l8 5-8 5z" fill="currentColor" stroke="none"/></svg>'
        : '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M5 3v10M11 3v10"/></svg>';
      break;
    }
  }

  $('#settings-path').textContent = store.installPath || 'Не выбрана';
  $('#settings-version').textContent = store.installed ? `Установлена ${store.version}` : 'Не установлена';
  $('#check-updates').disabled = !store.installed || busy;
  $('#verify-files').disabled = !store.installed || busy;
  $('#uninstall').disabled = !store.installed || busy;
}

function formatEta(sec) {
  if (sec < 60) return `${Math.max(1, Math.round(sec))} с`;
  const m = Math.round(sec / 60);
  return `${m} мин`;
}

function setState(state) {
  client.state = state;
  renderDock();
}

// Время в демо ускорено: реальная скорость показывается, а прогресс идёт быстрее.
function startTask(kind) {
  const total = kind === 'install' ? INSTALL_SIZE_MB : kind === 'update' ? UPDATE_SIZE_MB : 3120;
  const durationMs = kind === 'install' ? 14000 : kind === 'update' ? 5000 : 3500;
  client.task = { kind, total, done: 0, paused: false, speed: 18 };
  setState(kind === 'verify' ? 'verifying' : 'downloading');

  const step = 120;
  client.task.timer = setInterval(() => {
    const t = client.task;
    if (t.paused) return;
    t.done = Math.min(t.total, t.done + (t.total / durationMs) * step * (0.6 + Math.random() * 0.8));
    t.speed = 14 + Math.random() * 12;
    if (t.done >= t.total) finishTask();
    else renderDock();
  }, step);
}

function finishTask() {
  const { kind, timer } = client.task;
  clearInterval(timer);
  client.task = null;
  if (kind === 'install') {
    store.installed = true;
    store.version = store.latestVersion;
    toast('Игра установлена. Можно играть');
  } else if (kind === 'update') {
    store.version = store.latestVersion;
    toast(`Игра обновлена до версии ${store.version}`);
  } else {
    toast('Файлы игры в порядке');
  }
  saveStore();
  setState(deriveIdleState());
}

$('#dock-pause').addEventListener('click', () => {
  if (!client.task) return;
  client.task.paused = !client.task.paused;
  renderDock();
});

$('#play-btn').addEventListener('click', () => {
  switch (client.state) {
    case 'missing': openInstallDialog(); break;
    case 'outdated': startTask('update'); break;
    case 'ready':
      setState('running');
      setTimeout(() => setState(deriveIdleState()), 4000);
      break;
  }
});

async function openInstallDialog() {
  $('#install-path').value = store.installPath || await window.launcher.defaultInstallPath();
  $('#install-modal').returnValue = '';
  $('#install-modal').showModal();
}

$('#install-browse').addEventListener('click', async () => {
  const chosen = await window.launcher.chooseFolder($('#install-path').value);
  if (chosen) $('#install-path').value = chosen;
});

$('#install-modal').addEventListener('close', () => {
  if ($('#install-modal').returnValue !== 'install') return;
  const p = $('#install-path').value.trim();
  if (!p) return;
  store.installPath = p;
  saveStore();
  startTask('install');
});

/* ---------- Настройки ---------- */

function bindRange() {
  const r = $('#ram');
  const update = () => {
    $('#ram-out').textContent = `${r.value} ГБ`;
    r.style.setProperty('--fill', `${((r.value - r.min) / (r.max - r.min)) * 100}%`);
  };
  r.addEventListener('input', update);
  update();
}

$('#settings-change-path').addEventListener('click', async () => {
  const chosen = await window.launcher.chooseFolder(store.installPath || await window.launcher.defaultInstallPath());
  if (!chosen) return;
  store.installPath = chosen;
  saveStore();
  renderDock();
  toast('Папка с игрой изменена');
});

// Демо: имитирует выход новой версии на сервере.
$('#check-updates').addEventListener('click', () => {
  const [a, b, c] = store.latestVersion.split('.').map(Number);
  store.latestVersion = `${a}.${b}.${c + 1}`;
  saveStore();
  setState(deriveIdleState());
  toast(`Найдено обновление ${store.latestVersion}`);
});

$('#verify-files').addEventListener('click', () => startTask('verify'));

$('#uninstall').addEventListener('click', async () => {
  const ok = await confirmAction({
    title: 'Удалить игру?',
    text: `Файлы в папке ${store.installPath} будут удалены. Персонажи и покупки хранятся на сервере и останутся.`,
    ok: 'Удалить',
  });
  if (!ok) return;
  store.installed = false;
  store.version = null;
  saveStore();
  setState(deriveIdleState());
  toast('Игра удалена');
});

/* ---------- Старт ---------- */

loadStore();
spawnEmbers();
applyEmbers();
bindRange();
renderWallet();
renderHomeNews();
renderNewsFilters();
renderNewsList();
renderArticle();
renderShopFilters();
renderShopGrid();
renderShopDetail();
setState(deriveIdleState());
