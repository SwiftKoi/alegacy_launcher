'use strict';

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const appWindow = window.__TAURI__.window.getCurrentWindow();

const $ = (sel, root = document) => root.querySelector(sel);
const $$ = (sel, root = document) => [...root.querySelectorAll(sel)];

const COSMETICS_DIR = 'assets/cosmetics';
const LOCK_SVG = '<svg viewBox="0 0 12 12" aria-hidden="true"><rect x="2.5" y="5.5" width="7" height="5" rx="1"/><path d="M4 5.5V4a2 2 0 0 1 4 0v1.5"/></svg>';

const dateFmt = new Intl.DateTimeFormat('ru-RU', { day: 'numeric', month: 'long' });
const formatDate = (iso) => dateFmt.format(new Date(iso));

function escapeHtml(s) {
  return String(s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
}

/* ---------- Состояние из Rust ---------- */

let app = null;

function apply(view) {
  app = view;
  renderServers();
  renderDock();
  renderSettings();
}

async function call(command, args) {
  try {
    apply(await invoke(command, args));
    return true;
  } catch (error) {
    toast(error.message || String(error));
    return false;
  }
}

/* ---------- Навигация ---------- */

function showPage(name) {
  document.body.dataset.page = name;
  $$('.page').forEach((p) => { p.hidden = p.dataset.page !== name; });
  $$('.nav-link').forEach((b) => {
    if (b.dataset.target === name) b.setAttribute('aria-current', 'page');
    else b.removeAttribute('aria-current');
  });
  if (name === 'news') renderArticle();
}

document.addEventListener('click', (e) => {
  const target = e.target.closest('[data-target]');
  if (target) showPage(target.dataset.target);
});

/* ---------- Окно ---------- */

$('#wc-min').addEventListener('click', () => appWindow.minimize());
$('#wc-max').addEventListener('click', () => appWindow.toggleMaximize());
$('#wc-close').addEventListener('click', () => appWindow.close());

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

/* ---------- Уведомления и подтверждения ---------- */

let toastTimer;
function toast(text) {
  const el = $('#toast');
  el.textContent = text;
  el.classList.add('show');
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => el.classList.remove('show'), 3200);
}

function confirmAction({ title, text, ok, cancel = true }) {
  const dlg = $('#confirm-modal');
  $('#confirm-title').textContent = title;
  $('#confirm-text').textContent = text;
  $('#confirm-ok').textContent = ok;
  $('#confirm-cancel').hidden = !cancel;
  dlg.returnValue = '';
  dlg.showModal();
  return new Promise((resolve) => {
    dlg.addEventListener('close', () => resolve(dlg.returnValue === 'ok'), { once: true });
  });
}

/* ---------- Новости ---------- */

const SITE = 'https://alegacy.online';

let news = null;
let newsFailed = false;
let newsFilter = 'all';
let currentNewsId = null;
let renderedNewsId = null;
const articleBodies = new Map();

const newsTag = (n) => n.category || 'Новости';
const newsDate = (n) => formatDate(n.created * 1000);
const findNews = (id) => (news || []).find((n) => String(n.id) === String(id));
const newsPageOpen = () => document.body.dataset.page === 'news';

function newsStatusText() {
  return newsFailed ? 'Не удалось загрузить новости. Проверьте подключение к интернету.' : 'Загружаем новости…';
}

function renderHomeNews() {
  $('#home-news-list').innerHTML = news
    ? news.slice(0, 3).map((n) => `
    <li class="home-news-item">
      <button data-news="${n.id}">
        <span class="meta">${newsDate(n)}, ${escapeHtml(newsTag(n).toLowerCase())}</span>
        <span class="title">${escapeHtml(n.title)}</span>
      </button>
    </li>`).join('')
    : `<li class="news-note">${newsStatusText()}</li>`;
}

function renderNewsFilters() {
  const tags = ['all', ...new Set((news || []).map(newsTag))];
  $('#news-filters').innerHTML = tags.map((t) => `
    <button class="chip" data-tag="${escapeHtml(t)}" aria-pressed="${t === newsFilter}">${t === 'all' ? 'Все' : escapeHtml(t)}</button>`).join('');
}

function renderNewsList() {
  if (!news) {
    $('#news-list').innerHTML = `<li class="news-note">${newsStatusText()}</li>`;
    return;
  }
  const items = news.filter((n) => newsFilter === 'all' || newsTag(n) === newsFilter);
  $('#news-list').innerHTML = items.map((n) => `
    <li class="news-item">
      <button data-news="${n.id}" aria-current="${String(n.id) === String(currentNewsId)}">
        <span class="meta"><span>${newsDate(n)}</span><span class="tag">${escapeHtml(newsTag(n))}</span></span>
        <span class="title">${escapeHtml(n.title)}</span>
      </button>
    </li>`).join('');
}

/* Текст статьи приходит как HTML. В окно попадают только известные теги и проверенные ссылки. */
const ARTICLE_TAGS = new Set(['P', 'H1', 'H2', 'H3', 'H4', 'UL', 'OL', 'LI', 'STRONG', 'B', 'EM', 'I', 'U', 'S', 'BLOCKQUOTE', 'CODE', 'PRE', 'BR', 'HR', 'A', 'IMG']);
const ARTICLE_DROPPED = new Set(['SCRIPT', 'STYLE', 'IFRAME', 'OBJECT', 'EMBED', 'FORM', 'VIDEO', 'AUDIO']);

function articleImageUrl(src) {
  if (/^https?:\/\//i.test(src)) return src;
  if (/^[a-z][a-z0-9+.-]*:/i.test(src)) return null;
  return `${SITE}/${src.replace(/^(\.{0,2}\/)+/, '')}`;
}

function articleLinkUrl(href) {
  const wiki = href.match(/^alegacywiki:([^/]*)\/(.*)$/i);
  if (wiki) return `${SITE}/wiki/?c=${encodeURIComponent(wiki[1])}&p=${encodeURIComponent(wiki[2])}`;
  const article = href.match(/^alegacyarticle:(\d+)$/i);
  if (article) return `${SITE}/articles/view/${article[1]}`;
  if (/^https?:\/\//i.test(href)) return href;
  if (href.startsWith('/') && !href.startsWith('//')) return SITE + href;
  return null;
}

function copyArticleNodes(from, to) {
  for (const node of from.childNodes) {
    if (node.nodeType === Node.TEXT_NODE) {
      to.append(node.textContent);
    } else if (node.nodeType === Node.ELEMENT_NODE && !ARTICLE_DROPPED.has(node.tagName)) {
      if (!ARTICLE_TAGS.has(node.tagName)) {
        copyArticleNodes(node, to);
        continue;
      }
      const copy = document.createElement(node.tagName);
      if (node.tagName === 'IMG') {
        const src = articleImageUrl(node.getAttribute('src') || '');
        if (!src) continue;
        copy.src = src;
        copy.alt = node.getAttribute('alt') || '';
        copy.loading = 'lazy';
      }
      if (node.tagName === 'A') {
        const href = articleLinkUrl(node.getAttribute('href') || '');
        if (href) copy.href = href;
      }
      copyArticleNodes(node, copy);
      to.append(copy);
    }
  }
}

function fillArticleBody(html) {
  const host = $('#article-body');
  if (!host) return;
  host.textContent = '';
  copyArticleNodes(new DOMParser().parseFromString(html, 'text/html').body, host);
}

async function loadArticleBody(id) {
  const cached = articleBodies.get(id);
  if (cached) {
    fillArticleBody(cached);
    return;
  }
  try {
    const { contentHtml } = await invoke('fetch_article', { id: Number(id) });
    articleBodies.set(id, contentHtml);
    if (String(currentNewsId) === String(id)) fillArticleBody(contentHtml);
  } catch {
    if (String(currentNewsId) !== String(id)) return;
    $('#article-body').innerHTML = `<p>${escapeHtml(findNews(id).excerpt)}…</p><p class="news-empty">Полный текст загрузить не удалось.</p>`;
  }
}

function renderArticle() {
  const n = findNews(currentNewsId);
  const el = $('#news-article');
  renderedNewsId = n ? n.id : null;
  if (!n) {
    el.innerHTML = `<p class="news-empty">${news ? 'Выберите новость в списке слева.' : newsStatusText()}</p>`;
    return;
  }
  el.innerHTML = `
    <div class="meta"><span>${newsDate(n)}</span><span class="tag">${escapeHtml(newsTag(n))}</span></div>
    <h2>${escapeHtml(n.title)}</h2>
    <div class="article-body" id="article-body"><p class="news-empty">Загружаем статью…</p></div>
    <a class="btn btn-ghost article-site-link" href="${escapeHtml(SITE + n.url)}">Читать на сайте</a>`;
  el.scrollTop = 0;
  loadArticleBody(n.id);
}

function openNews(id) {
  currentNewsId = id;
  const n = findNews(id);
  if (n && newsFilter !== 'all' && newsTag(n) !== newsFilter) {
    newsFilter = 'all';
    renderNewsFilters();
  }
  renderNewsList();
  showPage('news');
}

async function refreshNews() {
  let offline = false;
  try {
    const view = await invoke('fetch_news');
    news = view.articles;
    offline = view.offline;
    newsFailed = false;
    if (!findNews(currentNewsId)) currentNewsId = news.length ? news[0].id : null;
  } catch {
    newsFailed = !news;
  }
  renderHomeNews();
  renderNewsFilters();
  renderNewsList();
  if (newsPageOpen() && String(renderedNewsId) !== String(currentNewsId)) renderArticle();
  if (offline) toast('Нет связи с сайтом, показаны сохранённые новости');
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

$('#news-article').addEventListener('click', (e) => {
  const link = e.target.closest('a');
  if (!link) return;
  e.preventDefault();
  if (!link.href) return;
  const known = link.href.match(/\/articles\/view\/(\d+)/);
  if (known && findNews(known[1]) && !link.classList.contains('article-site-link')) {
    openNews(known[1]);
    return;
  }
  invoke('open_url', { url: link.href }).catch((error) => toast(error.message || String(error)));
});

/* ---------- Косметика: пока только витрина, покупки появятся вместе с рунами ---------- */

let shopFilter = 'all';
let selectedCosmeticId = window.COSMETICS[0].id;

const stillSrc = (id) => `${COSMETICS_DIR}/posters/${id}.png`;
const animSrc = (id) => `${COSMETICS_DIR}/${id}.gif`;

function sortedCosmetics() {
  const R = window.RARITIES;
  return window.COSMETICS
    .filter((c) => shopFilter === 'all' || c.category === shopFilter)
    .sort((a, b) => R[b.rarity].order - R[a.rarity].order || a.name.localeCompare(b.name, 'ru'));
}

function renderShopFilters() {
  const cats = [['all', 'Все'], ...Object.entries(window.CATEGORIES)];
  $('#shop-filters').innerHTML = cats.map(([key, label]) => `
    <button class="chip" data-cat="${key}" aria-pressed="${key === shopFilter}">${label}</button>`).join('');
}

function renderShopGrid() {
  $('#shop-grid').innerHTML = sortedCosmetics().map((c) => `
    <button class="card" data-cosmetic="${c.id}" data-rarity="${c.rarity}" aria-pressed="${c.id === selectedCosmeticId}">
      <div class="card-art">
        <img class="still" src="${stillSrc(c.id)}" alt="" loading="lazy">
        <img class="anim" src="${animSrc(c.id)}" alt="" loading="lazy">
      </div>
      <span class="card-name">${escapeHtml(c.name)}</span>
      <span class="card-foot">
        <span class="card-rarity">${window.RARITIES[c.rarity].name}</span>
      </span>
    </button>`).join('');
}

function renderShopDetail() {
  const c = window.COSMETICS.find((x) => x.id === selectedCosmeticId);
  const el = $('#shop-detail');
  el.dataset.rarity = c.rarity;
  el.innerHTML = `
    <div class="detail-stage"><img src="${animSrc(c.id)}" alt="${escapeHtml(c.name)}"></div>
    <div class="detail-body">
      <div class="detail-rarity">${window.RARITIES[c.rarity].name} спутник</div>
      <h2>${escapeHtml(c.name)}</h2>
      <p class="detail-text">${escapeHtml(c.text)}</p>
      <p class="detail-cat">${window.CATEGORIES[c.category]}</p>
      <button class="btn btn-ghost" disabled>Покупки скоро</button>
    </div>`;
}

$('#shop-filters').addEventListener('click', (e) => {
  const chip = e.target.closest('[data-cat]');
  if (!chip) return;
  shopFilter = chip.dataset.cat;
  renderShopFilters();
  renderShopGrid();
});

$('#shop-grid').addEventListener('click', (e) => {
  const card = e.target.closest('[data-cosmetic]');
  if (!card) return;
  selectedCosmeticId = card.dataset.cosmetic;
  $$('.card', $('#shop-grid')).forEach((c) => c.setAttribute('aria-pressed', c === card));
  renderShopDetail();
});

/* ---------- Переключатель серверов ---------- */

let modSync = null;

const selectedServer = () => app.servers.find((s) => s.id === app.settings.selectedServer);

const usesProxy = (server) => Boolean(app.settings.useProxy && server.proxyAddress);

/* У сервера с прокси две строки: адрес другой, а моды и настройки те же. */
function serverRoutes(server) {
  const direct = { server, proxy: false, name: server.name, address: server.directAddress };
  if (!server.proxyAddress) return [direct];
  return [direct, { server, proxy: true, name: `${server.name}, прокси в России`, address: server.proxyAddress }];
}

function routeMeta({ server, proxy, address }) {
  if (!server.access) return `${LOCK_SVG}Нет доступа`;
  if (!address) return 'Адрес не задан';
  return `${escapeHtml(address)}<span data-ping="${escapeHtml(server.id)}" data-route="${proxy ? 'proxy' : 'direct'}"></span>`;
}

/* Пинг не влияет на запуск, поэтому ошибки замера просто оставляют прошлые цифры. */
let pings = {};
let pingBusy = false;

const pingText = (ms) => (ms === null ? 'нет ответа' : `${ms} мс`);

function renderPing() {
  $$('[data-ping]').forEach((el) => {
    const ping = pings[el.dataset.ping];
    el.textContent = ping ? `· ${pingText(ping[el.dataset.route])}` : '';
  });
}

async function refreshPing() {
  if (pingBusy || document.hidden || app.runningServer) return;
  pingBusy = true;
  try {
    const list = await invoke('ping_servers');
    pings = Object.fromEntries(list.map((p) => [p.id, p]));
    renderPing();
  } catch {
    // Следующий замер будет через полминуты.
  } finally {
    pingBusy = false;
  }
}

function setServerMenu(open) {
  $('#server-menu').hidden = !open;
  $('#server-toggle').setAttribute('aria-expanded', open);
}

function renderServers() {
  const toggle = $('#server-toggle');
  const current = selectedServer();
  const proxied = usesProxy(current);
  $('#server-current').textContent = proxied ? `${current.name}, прокси` : current.name;
  toggle.disabled = Boolean(app.runningServer || modSync);
  if (app.runningServer) setServerMenu(false);
  $('#server-menu').innerHTML = app.servers.flatMap(serverRoutes).map((route) => `
    <li role="presentation">
      <button class="server-option" role="option" data-server="${escapeHtml(route.server.id)}" data-proxy="${route.proxy}"
        aria-selected="${route.server === current && route.proxy === proxied}"
        ${route.server.access ? '' : 'data-locked aria-disabled="true"'}>
        <span class="server-option-name">${escapeHtml(route.name)}</span>
        <span class="server-option-meta">${routeMeta(route)}</span>
      </button>
    </li>`).join('');
  $('#current-ping').dataset.ping = current.id;
  $('#current-ping').dataset.route = proxied ? 'proxy' : 'direct';
  renderPing();
}

$('#server-toggle').addEventListener('click', () => setServerMenu($('#server-menu').hidden));

$('#server-menu').addEventListener('click', (e) => {
  const option = e.target.closest('[data-server]');
  if (!option) return;
  if (option.hasAttribute('data-locked')) {
    toast('Этот сервер доступен только тестерам');
    return;
  }
  setServerMenu(false);
  $('#server-toggle').focus();
  if (option.getAttribute('aria-selected') !== 'true') {
    call('select_server', { id: option.dataset.server, proxy: option.dataset.proxy === 'true' });
  }
});

document.addEventListener('click', (e) => {
  if (!e.target.closest('#server-switch')) setServerMenu(false);
});

document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape' && !$('#server-menu').hidden) {
    setServerMenu(false);
    $('#server-toggle').focus();
  }
});

/* ---------- Запуск игры ---------- */

function modSyncText() {
  if (modSync.phase !== 'download') return 'Проверяем моды сервера';
  const mb = (bytes) => Math.round(bytes / 1048576);
  return `${modSync.file}: ${mb(modSync.done)} из ${mb(modSync.total)} МБ`;
}

function dockState() {
  const server = selectedServer();
  if (modSync) {
    return { state: 'running', label: 'Обновление', disabled: true, title: 'Моды сервера', value: modSyncText() };
  }
  if (app.runningServer) {
    return { state: 'running', label: 'Игра запущена', disabled: true, title: 'Хорошей охоты', value: server.name };
  }
  if (!app.game.path) {
    return { state: 'idle', label: 'Указать игру', title: 'Vintage Story не найдена', value: 'Выберите папку, куда установлена игра' };
  }
  const version = app.game.version ? `Vintage Story ${app.game.version}` : 'Vintage Story';
  if (!server.address) {
    return { state: 'unavailable', label: 'Играть', disabled: true, title: version, value: 'Адрес этого сервера пока не задан' };
  }
  return { state: 'idle', label: 'Играть', title: version, value: app.game.path };
}

function renderDock() {
  const view = dockState();
  const btn = $('#play-btn');
  btn.dataset.state = view.state;
  btn.disabled = Boolean(view.disabled);
  $('#play-label').textContent = view.label;
  $('#dock-info-label').textContent = view.title;
  $('#dock-info-value').textContent = view.value;
}

/* Возвращает, можно ли запускать игру: при ошибке решает игрок, ведь старая сборка может подойти. */
async function syncMods() {
  modSync = { phase: 'check' };
  renderServers();
  renderDock();
  try {
    const { updated, removed } = await invoke('sync_mods');
    if (updated || removed) toast(`Моды обновлены: ${updated + removed}`);
    return true;
  } catch (error) {
    return confirmAction({
      title: 'Не удалось обновить моды',
      text: `${error.message || error}. Можно запустить игру с уже скачанными модами, но сервер может не пустить или игра поведёт себя странно.`,
      ok: 'Запустить так',
    });
  } finally {
    modSync = null;
    renderServers();
    renderDock();
  }
}

async function launchGame() {
  if (!(await syncMods())) return;
  try {
    apply(await invoke('launch'));
  } catch (error) {
    if (error.code !== 'game_running') {
      toast(error.message || String(error));
      return;
    }
    const retry = await confirmAction({
      title: 'Игра уже открыта',
      text: 'Закройте Vintage Story и попробуйте снова. Иначе подключение уйдёт в открытую игру, с её модами и настройками.',
      ok: 'Попробовать снова',
    });
    if (retry) launchGame();
  }
}

$('#play-btn').addEventListener('click', () => {
  if (!app.game.path) call('choose_game_folder');
  else launchGame();
});

listen('mods-progress', ({ payload }) => {
  if (!modSync) return;
  modSync = payload;
  renderDock();
});

listen('game-exited', async ({ payload }) => {
  apply(await invoke('get_state'));
  if (payload.success) return;
  confirmAction({
    title: 'Игра завершилась с ошибкой',
    text: `Подробности в журнале: ${payload.logPath}`,
    ok: 'Понятно',
    cancel: false,
  });
});

/* ---------- Настройки ---------- */

function renderSettings() {
  const { settings, game, servers } = app;
  $('#settings-path').textContent = game.path || 'Не выбрана';
  document.body.classList.toggle('no-embers', !settings.embers);
  $('#embers').checked = settings.embers;
  $('#hide-on-launch').checked = settings.minimizeOnLaunch;
  if (document.activeElement !== $('#launch-args')) $('#launch-args').value = settings.launchArgs;

  const restricted = servers.filter((s) => s.restricted);
  $('#settings-servers').hidden = restricted.length === 0;
  const host = $('#server-passwords');
  if (host.contains(document.activeElement)) return;
  host.innerHTML = restricted.map((s) => `
    <div class="setting">
      <div class="setting-text">
        <label class="setting-label" for="password-${escapeHtml(s.id)}">Пароль: ${escapeHtml(s.name)}</label>
        <span class="setting-hint">${s.hasPassword ? 'Сохранён на этом компьютере' : 'Если сервер его требует'}</span>
      </div>
      <div class="server-password">
        <input type="password" class="input" id="password-${escapeHtml(s.id)}" data-password="${escapeHtml(s.id)}" autocomplete="off" spellcheck="false">
        <button class="btn btn-ghost" data-save-password="${escapeHtml(s.id)}">Сохранить</button>
      </div>
    </div>`).join('');
}

$('#settings-change-path').addEventListener('click', () => call('choose_game_folder'));
$('#embers').addEventListener('change', (e) => call('update_settings', { patch: { embers: e.target.checked } }));
$('#hide-on-launch').addEventListener('change', (e) => call('update_settings', { patch: { minimizeOnLaunch: e.target.checked } }));
$('#launch-args').addEventListener('change', (e) => call('update_settings', { patch: { launchArgs: e.target.value.trim() } }));

$('#server-passwords').addEventListener('click', async (e) => {
  const btn = e.target.closest('[data-save-password]');
  if (!btn) return;
  const id = btn.dataset.savePassword;
  const password = $(`[data-password="${id}"]`).value;
  btn.blur();
  if (await call('set_server_password', { id, password })) toast(password ? 'Пароль сохранён' : 'Пароль удалён');
});

/* ---------- Старт ---------- */

spawnEmbers();
refreshNews();
setInterval(refreshNews, 10 * 60 * 1000);
renderHomeNews();
renderNewsFilters();
renderNewsList();
renderShopFilters();
renderShopGrid();
renderShopDetail();
invoke('get_state').then((view) => {
  apply(view);
  refreshPing();
  setInterval(refreshPing, 30000);
});
