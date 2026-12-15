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
  if (name === 'wiki') loadWiki();
  if (name === 'rules') loadRules();
  if (name === 'screenshots') refreshScreenshots();
  if (name === 'mods') refreshUserMods();
  if (name === 'settings' && settingsTab === 'game') refreshGameSettings();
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

function askAction({ title, text, ok, cancel = true, extra = '' }) {
  const dlg = $('#confirm-modal');
  $('#confirm-title').textContent = title;
  $('#confirm-text').textContent = text;
  $('#confirm-ok').textContent = ok;
  $('#confirm-ok').className = extra ? 'btn btn-ghost' : 'btn btn-primary';
  $('#confirm-cancel').hidden = !cancel;
  $('#confirm-cancel').textContent = cancel === true ? 'Отмена' : cancel;
  dlg.classList.toggle('modal-wide', Boolean(extra));
  $('#confirm-extra').hidden = !extra;
  $('#confirm-extra').textContent = extra;
  dlg.returnValue = '';
  dlg.showModal();
  return new Promise((resolve) => {
    dlg.addEventListener('close', () => resolve(dlg.returnValue), { once: true });
  });
}

const confirmAction = async (options) => (await askAction(options)) === 'ok';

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
const ARTICLE_TAGS = new Set(['P', 'H1', 'H2', 'H3', 'H4', 'UL', 'OL', 'LI', 'STRONG', 'B', 'EM', 'I', 'U', 'S', 'BLOCKQUOTE', 'CODE', 'PRE', 'BR', 'HR', 'A', 'IMG', 'DIV', 'TABLE', 'THEAD', 'TBODY', 'TR', 'TH', 'TD']);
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

function onArticleClick(e) {
  const link = e.target.closest('a');
  if (!link) return;
  e.preventDefault();
  if (!link.href) return;
  const wiki = link.href.match(/\/wiki\/\?c=[^&]*&p=([^&#]+)/);
  if (wiki && !link.classList.contains('article-site-link')) {
    openWikiPage(decodeURIComponent(wiki[1]));
    return;
  }
  const known = link.href.match(/\/articles\/view\/(\d+)/);
  if (known && findNews(known[1]) && !link.classList.contains('article-site-link')) {
    openNews(known[1]);
    return;
  }
  invoke('open_url', { url: link.href }).catch((error) => toast(error.message || String(error)));
}

$('#news-article').addEventListener('click', onArticleClick);
$('#wiki-article').addEventListener('click', onArticleClick);
$('#rules-article').addEventListener('click', onArticleClick);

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
  return `${escapeHtml(address)}<span data-ping="${escapeHtml(server.id)}" data-route="${proxy ? 'proxy' : 'direct'}"></span><span data-online="${escapeHtml(server.id)}"></span>`;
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
  $$('[data-online]').forEach((el) => {
    const status = statuses[el.dataset.online];
    el.textContent = status ? ` · ${onlineText(status)}` : '';
  });
}

/* Общий список серверов весит несколько мегабайт, поэтому спрашиваем его редко и только когда окно видно. */
let statuses = {};
let statusBusy = false;

function onlineText(status) {
  if (!status.online) return 'не в сети';
  return status.players === null ? 'в сети' : `${status.players} из ${status.max} игроков`;
}

async function refreshStatus() {
  if (statusBusy || document.hidden || app.runningServer) return;
  statusBusy = true;
  try {
    const list = await invoke('server_status');
    statuses = Object.fromEntries(list.map((s) => [s.id, s]));
    renderPing();
  } catch {
    // Оставляем прошлые цифры до следующего запроса.
  } finally {
    statusBusy = false;
  }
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
  $('#current-online').dataset.online = current.id;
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
    return { state: 'running', label: 'Игра запущена', disabled: true, title: 'Сервер', value: server.name };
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
    const { updated, removed, fallback } = await invoke('sync_mods');
    if (fallback) toast(`Сайт недоступен, моды сверены с Google Диском. Обновлено: ${updated}`);
    else if (updated || removed) toast(`Моды обновлены: ${updated + removed}`);
    return true;
  } catch (error) {
    if (error.code === 'mods_password') {
      return confirmAction({
        title: 'Нужен пароль сервера',
        text: `${error.message}. Укажите его в настройках лаунчера: он нужен и для скачивания модов. Можно запустить игру с уже скачанными модами, но сервер может не пустить.`,
        ok: 'Запустить так',
      });
    }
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
    closeMapFrame();
  } catch (error) {
    if (error.code !== 'game_running') {
      toast(error.message || String(error));
      return;
    }
    const answer = await askAction({
      title: 'Игра уже открыта',
      text: 'Закройте Vintage Story и попробуйте снова. Иначе подключение уйдёт в открытую игру, с её модами и настройками. Если закрыть игру принудительно, несохранённое в ней пропадёт.',
      ok: 'Попробовать снова',
      extra: 'Закрыть принудительно',
    });
    if (answer === 'extra') {
      try {
        await invoke('force_close_game');
      } catch (closeError) {
        toast(closeError.message || String(closeError));
        return;
      }
    }
    if (answer === 'extra' || answer === 'ok') launchGame();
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

/* ---------- Настройки игры ---------- */

let settingsTab = 'launcher';
let gameSettings = null;

$$('[data-settings-tab]').forEach((chip) => chip.addEventListener('click', () => {
  settingsTab = chip.dataset.settingsTab;
  $$('[data-settings-tab]').forEach((c) => c.setAttribute('aria-pressed', String(c === chip)));
  $('#settings-launcher').hidden = settingsTab !== 'launcher';
  $('#settings-game').hidden = settingsTab !== 'game';
  if (settingsTab === 'game') refreshGameSettings();
}));

function settingText(setting, value) {
  const shown = Math.round(value * setting.scale * 100) / 100;
  return `${shown}${setting.unit}`;
}

function settingControl(setting, value, locked) {
  const off = locked ? ' disabled' : '';
  if (setting.kind === 'bool') {
    return `<input type="checkbox" class="toggle" data-game-setting="${setting.key}"${value ? ' checked' : ''}${off} aria-label="${escapeHtml(setting.label)}">`;
  }
  if (setting.options.length) {
    const options = setting.options.map(([id, label]) => `<option value="${id}"${id === value ? ' selected' : ''}>${escapeHtml(label)}</option>`).join('');
    return `<select class="input game-select" data-game-setting="${setting.key}"${off} aria-label="${escapeHtml(setting.label)}">${options}</select>`;
  }
  return `<div class="game-range">
    <input type="range" data-game-setting="${setting.key}" min="${setting.min}" max="${setting.max}" step="${setting.step}" value="${value}"${off} aria-label="${escapeHtml(setting.label)}">
    <output data-game-value="${setting.key}">${escapeHtml(settingText(setting, value))}</output>
  </div>`;
}

// Заливка дорожки считается здесь: WebKitGTK рисует стандартную неверно.
function paintRange(input) {
  const part = (Number(input.value) - Number(input.min)) / (Number(input.max) - Number(input.min));
  input.style.setProperty('--fill', `${part * 100}%`);
}

function renderGameSettings() {
  if (!gameSettings) return;
  const { catalog, values, locked } = gameSettings;
  const query = $('#game-settings-search').value.trim().toLowerCase();
  $('#game-settings-note').hidden = !locked;
  const groups = new Map();
  catalog.filter((s) => !query || s.label.toLowerCase().includes(query)).forEach((s) => {
    if (!groups.has(s.group)) groups.set(s.group, []);
    groups.get(s.group).push(s);
  });
  $('#game-settings-list').innerHTML = [...groups].map(([group, settings]) => `
    <section class="settings-group">
      <h2>${escapeHtml(group)}</h2>
      ${settings.map((s) => `
        <div class="setting">
          <div class="setting-text">
            <span class="setting-label">${escapeHtml(s.label)}</span>
            ${s.hint ? `<span class="setting-hint">${escapeHtml(s.hint)}</span>` : ''}
          </div>
          ${settingControl(s, values[s.key], locked)}
        </div>`).join('')}
    </section>`).join('') || '<p class="news-note">Ничего не найдено.</p>';
  $$('#game-settings-list input[type="range"]').forEach(paintRange);
}

async function refreshGameSettings() {
  try {
    gameSettings = await invoke('get_client_settings');
    renderGameSettings();
  } catch (error) {
    toast(error.message || String(error));
  }
}

$('#game-settings-search').addEventListener('input', renderGameSettings);

$('#game-settings-list').addEventListener('input', (e) => {
  const key = e.target.dataset.gameSetting;
  if (!key || e.target.type !== 'range') return;
  const setting = gameSettings.catalog.find((s) => s.key === key);
  $(`[data-game-value="${key}"]`).textContent = settingText(setting, Number(e.target.value));
  paintRange(e.target);
});

$('#game-settings-list').addEventListener('change', async (e) => {
  const key = e.target.dataset.gameSetting;
  if (!key) return;
  const value = e.target.type === 'checkbox' ? e.target.checked : Number(e.target.value);
  try {
    await invoke('set_client_setting', { key, value, both: $('#game-settings-both').checked });
    gameSettings.values[key] = value;
  } catch (error) {
    toast(error.message || String(error));
    refreshGameSettings();
  }
});

/* ---------- Скриншоты ---------- */

let screenshots = [];
let shotIndex = -1;

function shotSrc(shot) {
  return window.__TAURI__.core.convertFileSrc(shot.path);
}

function renderScreenshots() {
  $('#shots-empty').hidden = screenshots.length > 0;
  $('#shots-grid').innerHTML = screenshots.map((shot, index) => {
    const src = shot.thumb ? ` src="${escapeHtml(window.__TAURI__.core.convertFileSrc(shot.thumb))}"` : '';
    return `
      <button class="shot" data-shot="${index}" aria-label="${escapeHtml(shot.name)}">
        <img data-thumb="${index}"${src} alt="" loading="lazy" decoding="async">
      </button>`;
  }).join('');
  makeMissingThumbs();
}

let thumbsRun = 0;

// Новый список отменяет прошлую очередь. Без миниатюры скриншот всё равно открывается целиком.
function makeMissingThumbs() {
  const run = ++thumbsRun;
  const queue = screenshots.map((shot, index) => index).filter((index) => !screenshots[index].thumb);
  const worker = async () => {
    while (queue.length && run === thumbsRun) {
      const index = queue.shift();
      try {
        const path = await invoke('screenshot_thumbnail', { name: screenshots[index].name });
        if (run !== thumbsRun) return;
        screenshots[index].thumb = path;
        $(`[data-thumb="${index}"]`).src = window.__TAURI__.core.convertFileSrc(path);
      } catch { /* файл повреждён или уже удалён */ }
    }
  };
  worker();
  worker();
}

async function refreshScreenshots() {
  try {
    screenshots = await invoke('list_screenshots');
    renderScreenshots();
  } catch (error) {
    toast(error.message || String(error));
  }
}

function showShot(index) {
  shotIndex = (index + screenshots.length) % screenshots.length;
  const shot = screenshots[shotIndex];
  $('#shot-image').src = shotSrc(shot);
  $('#shot-name').textContent = `${shot.name} · ${shotIndex + 1} из ${screenshots.length}`;
  const viewer = $('#shot-viewer');
  if (!viewer.open) viewer.showModal();
}

$('#shots-grid').addEventListener('click', (e) => {
  const shot = e.target.closest('[data-shot]');
  if (shot) showShot(Number(shot.dataset.shot));
});
$('#shot-prev').addEventListener('click', () => showShot(shotIndex - 1));
$('#shot-next').addEventListener('click', () => showShot(shotIndex + 1));
$('#shot-close').addEventListener('click', () => $('#shot-viewer').close());
$('#shot-viewer').addEventListener('keydown', (e) => {
  if ($('#confirm-modal').open) return;
  if (e.key === 'ArrowLeft') showShot(shotIndex - 1);
  if (e.key === 'ArrowRight') showShot(shotIndex + 1);
});
$('#shots-open').addEventListener('click', () => {
  invoke('open_screenshots_folder').catch((error) => toast(error.message || String(error)));
});
$('#shot-delete').addEventListener('click', async () => {
  const shot = screenshots[shotIndex];
  const ok = await confirmAction({ title: 'Удалить скриншот?', text: `Файл ${shot.name} будет удалён без возможности восстановления.`, ok: 'Удалить' });
  if (!ok) return;
  try {
    await invoke('delete_screenshot', { name: shot.name });
    await refreshScreenshots();
    if (screenshots.length) showShot(Math.min(shotIndex, screenshots.length - 1));
    else $('#shot-viewer').close();
  } catch (error) {
    toast(error.message || String(error));
  }
});

/* ---------- Свои моды ---------- */

function renderOptionalMods(optional) {
  $('#optional-mods').innerHTML = optional.map((item) => `
    <div class="setting optional-mod">
      <div class="setting-text">
        <span class="setting-label">${escapeHtml(item.name)} ${escapeHtml(item.version)}</span>
        <span class="setting-hint">${escapeHtml(item.description)}</span>
        <ol class="optional-steps">${item.steps.map((step) => `<li>${escapeHtml(step)}</li>`).join('')}</ol>
      </div>
      <div class="mod-actions">
        <button class="btn btn-ghost" data-open-logs>Открыть папку логов</button>
        <button class="btn btn-primary" data-install-optional="${escapeHtml(item.id)}"${item.installed && !item.updateAvailable ? ' disabled' : ''}>
          ${item.updateAvailable ? 'Обновить' : item.installed ? 'Установлен' : 'Установить'}
        </button>
      </div>
    </div>`).join('');
}

function renderUserMods({ mods, scopes, optional }) {
  renderOptionalMods(optional);
  $('#mods-empty').hidden = mods.length > 0;
  const list = $('#mods-list');
  list.hidden = mods.length === 0;
  list.innerHTML = mods.map((mod) => {
    const name = mod.info ? mod.info.name : mod.file;
    const details = mod.info ? [mod.info.version, mod.file].filter(Boolean).join(' · ') : 'Не удалось прочитать описание мода';
    const options = scopes.map(([id, label]) => `<option value="${escapeHtml(id)}"${id === mod.scope ? ' selected' : ''}>${escapeHtml(label)}</option>`).join('');
    return `
      <div class="setting">
        <div class="setting-text">
          <span class="setting-label">${escapeHtml(name)}</span>
          <span class="setting-hint">${escapeHtml(details)}</span>
          ${mod.inServerBuild ? '<span class="setting-hint mod-warning">Этот мод уже есть в сборке сервера, там игра возьмёт версию сервера.</span>' : ''}
        </div>
        <div class="mod-actions" data-mod-file="${escapeHtml(mod.file)}" data-mod-scope="${escapeHtml(mod.scope)}">
          <select class="input game-select" data-mod-move aria-label="Где подключать">${options}</select>
          <button class="btn btn-danger" data-mod-remove>Удалить</button>
        </div>
      </div>`;
  }).join('');
}

async function userModsAction(command, args) {
  try {
    renderUserMods(await invoke(command, args));
  } catch (error) {
    toast(error.message || String(error));
    if (command !== 'list_user_mods') refreshUserMods();
  }
}

function refreshUserMods() {
  return userModsAction('list_user_mods');
}

$('#mods-add').addEventListener('click', () => userModsAction('add_user_mod'));
$('#optional-mods').addEventListener('click', (e) => {
  const install = e.target.closest('[data-install-optional]');
  if (install) userModsAction('install_optional_mod', { id: install.dataset.installOptional });
  if (e.target.closest('[data-open-logs]')) {
    invoke('open_logs_folder').catch((error) => toast(error.message || String(error)));
  }
});
$('#open-logs').addEventListener('click', () => {
  invoke('open_logs_folder').catch((error) => toast(error.message || String(error)));
});
$('#clear-cache').addEventListener('click', async () => {
  const ok = await confirmAction({ title: 'Очистить кеш игры и модов?', text: 'Игра заново распакует моды, поэтому следующий запуск будет дольше.', ok: 'Очистить' });
  if (!ok) return;
  try {
    const freed = await invoke('clear_cache');
    toast(`Кеш очищен, освобождено ${Math.round(freed / 1048576)} МБ`);
  } catch (error) {
    toast(error.message || String(error));
  }
});
$('#mods-catalog').addEventListener('click', () => {
  invoke('open_url', { url: 'https://mods.vintagestory.at' }).catch((error) => toast(error.message || String(error)));
});
$('#mods-list').addEventListener('change', (e) => {
  if (!e.target.matches('[data-mod-move]')) return;
  const row = e.target.closest('.mod-actions');
  userModsAction('move_user_mod', { file: row.dataset.modFile, from: row.dataset.modScope, to: e.target.value });
});
$('#mods-list').addEventListener('click', async (e) => {
  if (!e.target.matches('[data-mod-remove]')) return;
  const row = e.target.closest('.mod-actions');
  const ok = await confirmAction({ title: 'Удалить мод?', text: `Файл ${row.dataset.modFile} будет удалён.`, ok: 'Удалить' });
  if (ok) userModsAction('remove_user_mod', { file: row.dataset.modFile, scope: row.dataset.modScope });
});

/* ---------- Вики ---------- */

let wikiCategories = null;
let wikiLoading = false;
let wikiPageSlug = null;
const wikiPages = new Map();

const bySort = (a, b) => a.sort - b.sort;

function wikiLink(page) {
  const current = page.slug === wikiPageSlug ? ' aria-current="true"' : '';
  return `<button class="wiki-link" data-wiki-page="${escapeHtml(page.slug)}"${current}>${escapeHtml(page.title)}</button>`;
}

function wikiBranch(category) {
  const children = wikiCategories.filter((c) => c.parentSlug === category.slug).sort(bySort);
  const pages = [...category.pages].sort(bySort);
  const hasCurrent = (c) => c.pages.some((p) => p.slug === wikiPageSlug)
    || wikiCategories.filter((x) => x.parentSlug === c.slug).some(hasCurrent);
  return `
    <details class="wiki-category"${hasCurrent(category) ? ' open' : ''}>
      <summary>${escapeHtml(category.name)}</summary>
      ${children.map(wikiBranch).join('')}
      ${pages.map(wikiLink).join('')}
    </details>`;
}

function renderWikiTree() {
  const host = $('#wiki-tree');
  if (!wikiCategories) {
    host.innerHTML = `<p class="news-empty">${wikiLoading ? 'Загружаем вики…' : 'Вики сейчас недоступна.'}</p>`;
    return;
  }
  const query = $('#wiki-search').value.trim().toLowerCase();
  if (query) {
    const found = wikiCategories.flatMap((c) => c.pages).filter((p) => p.title.toLowerCase().includes(query));
    host.innerHTML = found.map(wikiLink).join('') || '<p class="news-empty">Ничего не найдено.</p>';
    return;
  }
  host.innerHTML = wikiCategories.filter((c) => !c.parentSlug).sort(bySort).map(wikiBranch).join('');
}

async function loadWiki() {
  if (wikiCategories || wikiLoading) return;
  wikiLoading = true;
  renderWikiTree();
  try {
    wikiCategories = (await invoke('fetch_wiki_index')).categories;
  } catch {
    // Следующая попытка будет при новом открытии вкладки.
  }
  wikiLoading = false;
  renderWikiTree();
  if (!wikiPageSlug) $('#wiki-article').innerHTML = '<p class="news-empty">Выберите статью слева.</p>';
}

function renderWikiPage(page) {
  const step = (target, label) => (target ? `<button class="btn btn-ghost" data-wiki-page="${escapeHtml(target.slug)}">${label}: ${escapeHtml(target.title)}</button>` : '');
  const site = `${SITE}/wiki/?c=${encodeURIComponent(page.catSlug)}&p=${encodeURIComponent(page.slug)}`;
  const el = $('#wiki-article');
  el.innerHTML = `
    <div class="meta"><span>${escapeHtml(page.catName)}</span></div>
    <h2>${escapeHtml(page.title)}</h2>
    <div class="article-body" id="wiki-body"></div>
    <div class="wiki-steps">${step(page.prev, 'Назад')}${step(page.next, 'Дальше')}</div>
    <a class="btn btn-ghost article-site-link" href="${escapeHtml(site)}">Читать на сайте</a>`;
  copyArticleNodes(new DOMParser().parseFromString(page.contentHtml, 'text/html').body, $('#wiki-body'));
  el.scrollTop = 0;
}

async function openWikiPage(slug) {
  wikiPageSlug = slug;
  if (document.body.dataset.page !== 'wiki') showPage('wiki');
  renderWikiTree();
  const el = $('#wiki-article');
  if (!wikiPages.has(slug)) el.innerHTML = '<p class="news-empty">Загружаем статью…</p>';
  try {
    const page = wikiPages.get(slug) || await invoke('fetch_wiki_page', { slug });
    wikiPages.set(slug, page);
    if (wikiPageSlug === slug) renderWikiPage(page);
  } catch {
    if (wikiPageSlug === slug) el.innerHTML = '<p class="news-empty">Не удалось загрузить статью.</p>';
  }
}

$('#wiki-search').addEventListener('input', renderWikiTree);
$('#page-wiki').addEventListener('click', (e) => {
  const link = e.target.closest('[data-wiki-page]');
  if (link) openWikiPage(link.dataset.wikiPage);
});

/* ---------- Правила ---------- */

let rulesSections = null;
let rulesLoading = false;
let rulesCurrent = null;

function renderRules() {
  const list = $('#rules-list');
  const el = $('#rules-article');
  if (!rulesSections) {
    list.innerHTML = '';
    el.innerHTML = rulesLoading
      ? '<p class="news-empty">Загружаем правила…</p>'
      : `<p class="news-empty">Правила сейчас недоступны.</p><a class="btn btn-ghost article-site-link" href="${SITE}/rules">Читать на сайте</a>`;
    return;
  }
  list.innerHTML = rulesSections.map((section) => `
    <li class="news-item"><button data-rules="${escapeHtml(section.id)}"${section.id === rulesCurrent ? ' aria-current="true"' : ''}>
      <span class="title">${escapeHtml(section.name)}</span>
    </button></li>`).join('');
  const section = rulesSections.find((s) => s.id === rulesCurrent);
  el.innerHTML = `
    <h2>${escapeHtml(section.name)}</h2>
    <div class="article-body" id="rules-body"></div>
    <a class="btn btn-ghost article-site-link" href="${SITE}/rules">Читать на сайте</a>`;
  copyArticleNodes(section.node, $('#rules-body'));
  el.scrollTop = 0;
}

function parseRules(html) {
  const doc = new DOMParser().parseFromString(html, 'text/html');
  const sections = [...doc.querySelectorAll('.rules-menu-link')].map((link) => {
    const id = (link.getAttribute('href') || '').slice(1);
    return { id, name: link.textContent.trim(), node: doc.getElementById(id) };
  }).filter((section) => section.node);
  return sections.length ? sections : null;
}

async function loadRules() {
  if (rulesSections || rulesLoading) return;
  rulesLoading = true;
  renderRules();
  try {
    rulesSections = parseRules(await invoke('fetch_rules'));
    rulesCurrent = rulesSections && rulesSections[0].id;
  } catch {
    // Следующая попытка будет при новом открытии вкладки.
  }
  rulesLoading = false;
  renderRules();
}

$('#rules-list').addEventListener('click', (e) => {
  const button = e.target.closest('[data-rules]');
  if (!button) return;
  rulesCurrent = button.dataset.rules;
  renderRules();
});

/* ---------- Карта ---------- */

// Карта опрашивает сайт и держит видеопамять, во время игры это ни к чему.
function closeMapFrame() {
  const frame = $('#map-frame');
  frame.removeAttribute('src');
  frame.replaceWith(frame.cloneNode());
  if (document.body.dataset.page === 'map') showPage('home');
}

$('#open-map').addEventListener('click', async () => {
  const frame = $('#map-frame');
  if (!frame.src) {
    const url = await invoke('map_embed_url').catch(() => null);
    if (!url) {
      invoke('open_map').catch((error) => toast(error.message || String(error)));
      return;
    }
    frame.src = url;
  }
  showPage('map');
  $('#open-map').setAttribute('aria-current', 'page');
});

/* ---------- Обновление лаунчера ---------- */

let updateOffered = null;

async function installUpdate() {
  const btn = $('#update-btn');
  btn.disabled = true;
  try {
    await invoke('install_update');
  } catch (error) {
    toast(error.message || String(error));
    btn.disabled = false;
  }
}

async function checkUpdate() {
  const version = await invoke('check_update').catch(() => null);
  if (!version) return;
  const btn = $('#update-btn');
  btn.textContent = `Обновить до ${version}`;
  btn.hidden = false;
  // Окно показывается один раз. Если игра запущена, предложим при следующей проверке.
  if (version === updateOffered || app.runningServer || modSync || $('#confirm-modal').open) return;
  updateOffered = version;
  const ok = await confirmAction({
    title: 'Вышло обновление лаунчера',
    text: `Версия ${version} уже скачана. Лаунчер установит её и перезапустится.`,
    ok: 'Обновить',
    cancel: 'Позже',
  });
  if (ok) installUpdate();
}

$('#update-btn').addEventListener('click', installUpdate);

/* ---------- Старт ---------- */

window.__TAURI__.app.getVersion().then((version) => {
  $('#brand-version').textContent = `v ${version}`;
});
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
  refreshStatus();
  setInterval(refreshStatus, 5 * 60 * 1000);
  checkUpdate();
  setInterval(checkUpdate, 4 * 60 * 60 * 1000);
});
