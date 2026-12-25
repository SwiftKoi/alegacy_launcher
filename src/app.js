'use strict';

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const appWindow = window.__TAURI__.window.getCurrentWindow();

const $ = (sel, root = document) => root.querySelector(sel);
const $$ = (sel, root = document) => [...root.querySelectorAll(sel)];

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
  renderUpdateUI();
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

/* ---------- Отложенный индикатор загрузки (без мигания) ---------- */

const LOAD_SHOW_DELAY = 280;
const LOAD_MIN_DWELL = 220;
const pageLoads = new Map();
let pageLoadSeq = 0;
let pageLoaderShownAt = 0;
let pageLoaderHideTimer = null;

function syncPageLoader() {
  const el = $('#page-loader');
  if (!el) return;
  const page = document.body.dataset.page;
  let active = null;
  for (const item of pageLoads.values()) {
    if (item.page === page && item.ready) active = item;
  }
  if (active) {
    clearTimeout(pageLoaderHideTimer);
    pageLoaderHideTimer = null;
    $('#page-loader-label').textContent = active.label;
    if (el.hidden) {
      el.hidden = false;
      pageLoaderShownAt = performance.now();
      requestAnimationFrame(() => el.classList.add('is-visible'));
    } else {
      el.classList.add('is-visible');
    }
    return;
  }
  if (el.hidden) return;
  const elapsed = performance.now() - pageLoaderShownAt;
  const wait = Math.max(0, LOAD_MIN_DWELL - elapsed);
  clearTimeout(pageLoaderHideTimer);
  pageLoaderHideTimer = setTimeout(() => {
    el.classList.remove('is-visible');
    setTimeout(() => {
      if (!el.classList.contains('is-visible')) el.hidden = true;
    }, 180);
  }, wait);
}

function beginPageLoad(page, label = 'Загрузка…') {
  const id = ++pageLoadSeq;
  const entry = { page, label, ready: false, timer: null };
  entry.timer = setTimeout(() => {
    entry.ready = true;
    syncPageLoader();
  }, LOAD_SHOW_DELAY);
  pageLoads.set(id, entry);

  let finished = false;
  return () => {
    if (finished) return;
    finished = true;
    clearTimeout(entry.timer);
    pageLoads.delete(id);
    syncPageLoader();
  };
}

/* ---------- Навигация ---------- */

const WORLD_PAGES = new Set(['wiki', 'map', 'rules']);

function closeWorldMenu() {
  const menu = $('#nav-world-menu');
  const btn = $('#nav-world-btn');
  if (menu) menu.hidden = true;
  if (btn) btn.setAttribute('aria-expanded', 'false');
}

function showPage(name) {
  closeWorldMenu();
  document.body.dataset.page = name;
  $$('.page').forEach((p) => { p.hidden = p.dataset.page !== name; });
  $$('.nav-link[data-target], .titlebar-icon-btn[data-target], .brand-version-btn[data-target]').forEach((b) => {
    if (b.dataset.target === name) b.setAttribute('aria-current', 'page');
    else b.removeAttribute('aria-current');
  });
  const worldBtn = $('#nav-world-btn');
  if (worldBtn) {
    if (WORLD_PAGES.has(name)) worldBtn.setAttribute('aria-current', 'page');
    else worldBtn.removeAttribute('aria-current');
  }
  $$('.nav-menu-item').forEach((item) => {
    const key = item.dataset.target || item.dataset.worldPage;
    if (key === name) item.setAttribute('aria-current', 'page');
    else item.removeAttribute('aria-current');
  });
  syncPageLoader();
  if (name === 'news') renderArticle();
  if (name === 'cosmetics') loadCosmeticsFrame();
  if (name === 'wiki') loadWiki();
  if (name === 'rules') loadRules();
  if (name === 'screenshots') refreshScreenshots();
  if (name === 'changelog') renderChangelogPage();
  if (name === 'mods') {
    refreshUserMods();
    loadServerModsCatalog();
  }
  if (name === 'settings' && settingsTab === 'game') refreshGameSettings();
}

$('#nav-world-btn')?.addEventListener('click', (e) => {
  e.stopPropagation();
  const menu = $('#nav-world-menu');
  const open = menu.hidden;
  menu.hidden = !open;
  e.currentTarget.setAttribute('aria-expanded', String(open));
});

document.addEventListener('click', (e) => {
  if (!e.target.closest('#nav-world')) closeWorldMenu();
  const target = e.target.closest('[data-target]');
  if (target) showPage(target.dataset.target);
});

document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape' && !$('#nav-world-menu')?.hidden) closeWorldMenu();
});

/* ---------- Окно ---------- */

$('#wc-min').addEventListener('click', () => appWindow.minimize());
$('#wc-max').addEventListener('click', () => appWindow.toggleMaximize());
$('#wc-close').addEventListener('click', () => appWindow.close());

/* ---------- Искры ---------- */

function spawnEmbers() {
  const host = $('.embers');
  const frag = document.createDocumentFragment();
  for (let i = 0; i < 16; i++) {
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
  dlg.querySelector('.modal-body')?.focus();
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

/* Текст статьи приходит как HTML. В окно попадают только известные теги, безопасные вики-классы и проверенные ссылки. */
const ARTICLE_TAGS = new Set(['P', 'H1', 'H2', 'H3', 'H4', 'UL', 'OL', 'LI', 'STRONG', 'B', 'EM', 'I', 'U', 'S', 'SPAN', 'BLOCKQUOTE', 'CODE', 'PRE', 'BR', 'HR', 'A', 'IMG', 'DIV', 'TABLE', 'THEAD', 'TBODY', 'TR', 'TH', 'TD']);
const ARTICLE_DROPPED = new Set(['SCRIPT', 'STYLE', 'IFRAME', 'OBJECT', 'EMBED', 'FORM', 'VIDEO', 'AUDIO']);
const SAFE_WIKI_CLASS = /^(?:wiki-[a-z0-9-]+|craft-[a-z0-9-]+|dlg-[a-z0-9-]+|callout(?:-[a-z0-9-]+)?|attr-[a-z0-9-]+|quality-[a-z0-9-]+|item-meta-[a-z0-9-]+|table-scroll|fas|far|fa-[a-z0-9-]+)$/;

function filterSafeClasses(classAttr) {
  if (!classAttr) return '';
  return classAttr.split(/\s+/).filter((c) => SAFE_WIKI_CLASS.test(c)).join(' ');
}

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

function copyArticleNodes(from, to, opts = {}) {
  const keepWikiClasses = Boolean(opts.wiki);
  for (const node of from.childNodes) {
    if (node.nodeType === Node.TEXT_NODE) {
      to.append(node.textContent);
    } else if (node.nodeType === Node.ELEMENT_NODE && !ARTICLE_DROPPED.has(node.tagName)) {
      if (!ARTICLE_TAGS.has(node.tagName)) {
        copyArticleNodes(node, to, opts);
        continue;
      }
      const copy = document.createElement(node.tagName);
      if (keepWikiClasses) {
        const safeCls = filterSafeClasses(node.getAttribute('class') || '');
        if (safeCls) copy.className = safeCls;
        const id = node.getAttribute('id');
        if (id && /^[\p{L}\p{N}_-]+$/u.test(id)) copy.id = id;
        const label = node.getAttribute('data-label');
        if (label) copy.dataset.label = label;
      }
      if (node.tagName === 'IMG') {
        const src = articleImageUrl(node.getAttribute('src') || '');
        if (!src) continue;
        copy.src = src;
        copy.alt = node.getAttribute('alt') || '';
        copy.loading = 'lazy';
        copy.decoding = 'async';
      }
      if (node.tagName === 'A') {
        const href = articleLinkUrl(node.getAttribute('href') || '');
        if (href) copy.href = href;
      }
      copyArticleNodes(node, copy, opts);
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
  const done = beginPageLoad('news', 'Загрузка статьи…');
  try {
    const { contentHtml } = await invoke('fetch_article', { id: Number(id) });
    articleBodies.set(id, contentHtml);
    if (String(currentNewsId) === String(id)) fillArticleBody(contentHtml);
  } catch {
    if (String(currentNewsId) !== String(id)) return;
    $('#article-body').innerHTML = `<p>${escapeHtml(findNews(id).excerpt)}…</p><p class="news-empty">Полный текст загрузить не удалось.</p>`;
  } finally {
    done();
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
    <div class="article-body" id="article-body"></div>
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

/* ---------- Косметика (живой 3D-каталог с сайта) ---------- */

let cosmeticsLoading = false;

function closeCosmeticsFrame() {
  const frame = $('#cosmetics-frame');
  if (!frame) return;
  frame.removeAttribute('src');
  frame.replaceWith(frame.cloneNode());
  if (document.body.dataset.page === 'cosmetics') showPage('home');
}

async function loadCosmeticsFrame() {
  const frame = $('#cosmetics-frame');
  if (!frame || frame.src || cosmeticsLoading) return;
  cosmeticsLoading = true;
  const done = beginPageLoad('cosmetics', 'Загрузка косметики…');
  let settled = false;
  const finish = () => {
    if (settled) return;
    settled = true;
    done();
  };
  try {
    const url = await invoke('cosmetics_embed_url').catch(() => null);
    if (!url) {
      finish();
      invoke('open_url', { url: `${SITE}/cosmetics` }).catch((error) => toast(error.message || String(error)));
      showPage('home');
      return;
    }
    frame.addEventListener('load', finish, { once: true });
    setTimeout(finish, 12000);
    frame.src = url;
  } finally {
    cosmeticsLoading = false;
  }
}

window.addEventListener('message', (e) => {
  if (e.origin !== SITE) return;
  if (e.data && e.data.type === 'alegacy-open-url' && typeof e.data.url === 'string') {
    invoke('open_url', { url: e.data.url }).catch((error) => toast(error.message || String(error)));
  }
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
    closeCosmeticsFrame();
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

async function askTelemetryConsentIfNeeded() {
  if (app.settings.selectedServer !== 'creative') return;
  if (app.settings.telemetryConsent != null) return;
  const dlg = $('#telemetry-modal');
  if (!dlg) return;
  const choice = await new Promise((resolve) => {
    dlg.addEventListener('close', () => resolve(dlg.returnValue || 'deny'), { once: true });
    dlg.showModal();
    dlg.querySelector('.modal-body')?.focus();
  });
  const consent = choice === 'allow' ? 'allow' : 'deny';
  await call('update_settings', { patch: { telemetryConsent: consent } });
}

let reportModalCtx = null;

function openReportModal({ title, text, serverId, reason, placeholder, submitLabel }) {
  const dlg = $('#report-modal');
  if (!dlg) return;
  reportModalCtx = { serverId: serverId || app.settings.selectedServer, reason: reason || 'manual' };
  $('#report-title').textContent = title;
  $('#report-text').textContent = text;
  const noteEl = $('#report-note');
  noteEl.value = '';
  noteEl.placeholder = placeholder || 'Например: фризит при открытии справочника или возле базы';
  const submit = $('#report-submit');
  submit.disabled = false;
  submit.textContent = submitLabel || 'Отправить логи';
  dlg.showModal();
  dlg.querySelector('.modal-body')?.focus();
}

$('#report-cancel')?.addEventListener('click', () => $('#report-modal')?.close());
$('#report-modal')?.addEventListener('click', (e) => {
  if (e.target === e.currentTarget) e.currentTarget.close();
});
$('#report-submit')?.addEventListener('click', async () => {
  if (!reportModalCtx) return;
  const submit = $('#report-submit');
  const note = $('#report-note').value.trim();
  submit.disabled = true;
  submit.textContent = 'Отправляем…';
  try {
    await invoke('send_diagnostic_report', {
      serverId: reportModalCtx.serverId,
      reason: reportModalCtx.reason,
      note: note || null,
    });
    $('#report-modal').close();
    toast('Логи отправлены — спасибо!');
  } catch (error) {
    toast(error.message || String(error));
    submit.disabled = false;
    submit.textContent = 'Отправить логи';
  }
});

$('#play-btn').addEventListener('click', async () => {
  if (!app.game.path) {
    call('choose_game_folder');
    return;
  }
  await askTelemetryConsentIfNeeded();
  launchGame();
});

listen('mods-progress', ({ payload }) => {
  if (!modSync) return;
  modSync = payload;
  renderDock();
});

listen('game-exited', async ({ payload }) => {
  apply(await invoke('get_state'));
  if (payload.success) return;
  const autoNote = app.settings.telemetryConsent === 'allow'
    ? ' Логи уже отправлены автоматически — при желании допишите комментарий и отправьте повторно.'
    : '';
  openReportModal({
    title: 'Игра завершилась с ошибкой',
    text: `Подробности в журнале: ${payload.logPath}.${autoNote}`,
    serverId: payload.server,
    reason: 'crash',
    placeholder: 'Что происходило перед вылетом? (необязательно)',
    submitLabel: 'Отправить логи разработчикам',
  });
});

/* ---------- Настройки ---------- */

function renderSettings() {
  const { settings, game, servers } = app;
  $('#settings-path').textContent = game.path || 'Не выбрана';
  document.body.classList.toggle('no-embers', !settings.embers);
  $('#embers').checked = settings.embers;
  $('#hide-on-launch').checked = settings.minimizeOnLaunch;
  if ($('#telemetry-consent')) $('#telemetry-consent').checked = settings.telemetryConsent === 'allow';
  if ($('#dotnet-perf')) $('#dotnet-perf').checked = Boolean(settings.dotnetPerf);
  if ($('#use-optimum')) {
    const optInstalled = Boolean(optimumStatus?.installed && !optimumStatus?.needsReinstall);
    $('#use-optimum').checked = Boolean(settings.useOptimum && optInstalled);
    const hint = $('#optimum-setting-hint');
    if (hint) {
      if (optimumStatus?.unsupportedReason) {
        hint.textContent = optimumStatus.unsupportedReason;
      } else if (optimumStatus?.needsReinstall) {
        hint.textContent = 'Версия игры изменилась — обновите Optimum в разделе «Моды → Дополнения».';
      } else if (optimumStatus?.installed) {
        hint.textContent = `Установлен v${optimumStatus.installedVersion} для VS ${optimumStatus.gameVersion || '—'} (изолированная папка).`;
      } else {
        hint.textContent = 'Не установлен — включите или установите в разделе «Моды → Дополнения».';
      }
    }
  }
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

$('#settings-change-path').addEventListener('click', async () => {
  if (await call('choose_game_folder')) refreshOptimumStatus(false);
});
$('#embers').addEventListener('change', (e) => call('update_settings', { patch: { embers: e.target.checked } }));
$('#hide-on-launch').addEventListener('change', (e) => call('update_settings', { patch: { minimizeOnLaunch: e.target.checked } }));
$('#telemetry-consent')?.addEventListener('change', (e) =>
  call('update_settings', { patch: { telemetryConsent: e.target.checked ? 'allow' : 'deny' } }),
);
$('#send-report-btn')?.addEventListener('click', () => {
  const srv = app.servers.find((s) => s.id === app.settings.selectedServer);
  openReportModal({
    title: 'Отправить отчёт о лагах',
    text: `Отправим обезличенные логи последней сессии для «${srv?.name || app.settings.selectedServer}» (FPS, фризы, видеокарта и ошибки). Личных данных и паролей в них нет.`,
    serverId: app.settings.selectedServer,
    reason: 'manual',
    placeholder: 'Где и когда лагало? (необязательно)',
    submitLabel: 'Отправить отчёт',
  });
});
$('#launch-args').addEventListener('change', (e) => call('update_settings', { patch: { launchArgs: e.target.value.trim() } }));
$('#dotnet-perf')?.addEventListener('change', async (e) => {
  const ok = await call('update_settings', { patch: { dotnetPerf: e.target.checked } });
  if (ok) renderOptionalMods(optionalModsList);
});
$('#use-optimum')?.addEventListener('change', async (e) => {
  const want = e.target.checked;
  if (want && (!optimumStatus?.installed || optimumStatus?.needsReinstall)) {
    e.target.checked = false;
    if (optimumStatus?.unsupportedReason) {
      toast(optimumStatus.unsupportedReason);
      return;
    }
    const ok = await confirmAction({
      title: 'Установить клиент Optimum?',
      text: `Лаунчер скачает официальный оверлей (~10 МБ) для вашей Vintage Story ${optimumStatus?.gameVersion || ''} в изолированную папку, не изменяя файлы игры.`,
      ok: 'Установить',
    });
    if (ok) await installOptimumFlow();
    return;
  }
  await toggleOptimumFlow(want);
});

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
  const done = beginPageLoad('screenshots', 'Загрузка скриншотов…');
  try {
    screenshots = await invoke('list_screenshots');
    renderScreenshots();
  } catch (error) {
    toast(error.message || String(error));
  } finally {
    done();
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

/* ---------- Свои моды и каталог сервера ---------- */

let modsActiveTab = 'addons';
let userModsCount = 0;
let optionalModsList = [];
let addonsCategory = 'all';
let serverModsCatalog = null; // { groups: [...], total: number, byId: Map, offline: bool }
let serverModsLoading = false;
let serverModsCategory = 'all';
let optimumStatus = null;
let optimumBusy = false;
let optimumProgress = null;

function buildAllAddons() {
  const dotnetOn = Boolean(app?.settings?.dotnetPerf);
  const opt = optimumStatus;
  const optInstalled = Boolean(opt?.installed);
  const optEnabled = Boolean(opt?.enabled && app?.settings?.useOptimum);
  const optVer = optInstalled
    ? `v${opt.installedVersion}${opt.gameVersion ? ` · VS ${opt.gameVersion}` : ''}`
    : (opt?.latestVersion ? `v${opt.latestVersion}${opt.gameVersion ? ` · VS ${opt.gameVersion}` : ''}` : (opt?.gameVersion ? `VS ${opt.gameVersion}` : 'Оверлей клиента'));

  const runtimeAddons = [
    {
      id: '__optimum__',
      kind: 'optimum',
      name: 'Optimum Client',
      versionLabel: optVer,
      category: 'Производительность',
      description: 'Оптимизированный клиентский движок Vintage Story: стабильный FPS, быстрый рендер чанков, FSR 1.0 и меньше фризов. Ставится в отдельную папку без изменения оригинальной игры.',
      steps: [
        'Скачивает официальный оверлей Optimum (~10 МБ) с GitHub Releases и проверяет SHA-256.',
        'Автоматически подбирает версию Optimum под вашу установленную Vintage Story и собирает изолированную копию (исходная папка игры остаётся нетронутой).',
        'При установке один раз применяет патчи к изолированной копии — дальнейшие запуски мгновенные.',
        'В любой момент можно выключить или полностью удалить без переустановки игры.',
        'Работает только с официальным клиентом Vintage Story на Windows x64 и Linux x64.',
      ],
      icon: 'https://alegacy.online/launcher/optimum/logo.svg',
      url: 'https://mods.vintagestory.at/optimum',
      installed: optEnabled,
      optStatus: opt,
    },
    {
      id: '__dotnet_perf__',
      kind: 'dotnet',
      name: 'Alegacy Boost',
      versionLabel: 'Ускорение запуска и памяти',
      category: 'Производительность',
      description: 'Включает оптимизированный режим работы .NET при запуске игры: параллельный Server GC + DATAS, Dynamic PGO и быстрый JIT циклов. Снижает микрофризы и ускоряет вход.',
      steps: [
        'DOTNET_gcServer=1 — параллельная сборка мусора на всех ядрах вместо долгих пауз главного потока.',
        'DOTNET_GCDynamicAdaptationMode=1 (DATAS) — адаптивный размер кучи, чтобы игра не занимала лишнюю ОЗУ.',
        'DOTNET_TieredPGO=1 и DOTNET_TC_QuickJitForLoops=1 — ускорение старта и профильная оптимизация горячих циклов рендера.',
        'DOTNET_ReadyToRun=1 — использование предкомпилированных образов для быстрого запуска.',
        'На ПК с 12 ГБ ОЗУ и меньше дополнительно выставляется DOTNET_GCHighMemoryPercent=75 против ухода в swap.',
      ],
      icon: '',
      url: '',
      installed: dotnetOn,
    },
  ];

  return [
    ...runtimeAddons,
    ...optionalModsList.map((m) => ({ ...m, kind: 'mod', versionLabel: `v${m.version}` })),
  ];
}

async function refreshOptimumStatus(checkRemote = false) {
  try {
    optimumStatus = await invoke('get_optimum_status', { checkRemote });
    if (app) renderSettings();
    renderOptionalMods(optionalModsList);
  } catch {}
}

async function installOptimumFlow() {
  if (optimumBusy) return;
  optimumBusy = true;
  optimumProgress = { phase: 'lookup', done: 0, total: 0, text: 'Подготовка установки Optimum…' };
  renderOptionalMods(optionalModsList);
  try {
    optimumStatus = await invoke('install_optimum');
    app = await invoke('get_state');
    renderSettings();
    toast(`Optimum v${optimumStatus.installedVersion} установлен и включён`);
  } catch (error) {
    toast(error.message || String(error));
  } finally {
    optimumBusy = false;
    optimumProgress = null;
    renderOptionalMods(optionalModsList);
  }
}

async function toggleOptimumFlow(enabled) {
  if (optimumBusy) return;
  try {
    optimumStatus = await invoke('set_optimum_enabled', { enabled });
    app = await invoke('get_state');
    renderSettings();
    renderOptionalMods(optionalModsList);
    toast(enabled ? 'Клиент Optimum включён' : 'Клиент Optimum выключен — используется обычная игра');
  } catch (error) {
    toast(error.message || String(error));
    if (app) renderSettings();
  }
}

async function removeOptimumFlow() {
  if (optimumBusy) return;
  const ok = await confirmAction({
    title: 'Удалить клиент Optimum?',
    text: 'Изолированная папка и кэш Optimum будут удалены. Исходные файлы Vintage Story не затронуты.',
    ok: 'Удалить',
  });
  if (!ok) return;
  optimumBusy = true;
  renderOptionalMods(optionalModsList);
  try {
    optimumStatus = await invoke('remove_optimum');
    app = await invoke('get_state');
    renderSettings();
    toast('Клиент Optimum удалён');
  } catch (error) {
    toast(error.message || String(error));
  } finally {
    optimumBusy = false;
    renderOptionalMods(optionalModsList);
  }
}

listen('optimum-progress', ({ payload }) => {
  optimumProgress = payload;
  renderOptionalMods(optionalModsList);
});

function updateModsHeroMeta() {
  const meta = $('#mods-hero-meta');
  if (!meta) return;
  const totalAddons = optionalModsList.length + 2;
  const parts = [
    `<span>${wikiSvg('fa-star')} ${pluralRu(totalAddons, 'дополнение', 'дополнения', 'дополнений')}</span>`,
    `<span>${wikiSvg('fa-cube')} ${pluralRu(userModsCount, 'свой мод', 'своих мода', 'своих модов')}</span>`,
  ];
  if (serverModsCatalog) {
    parts.push(`<span>${wikiSvg('fa-layer-group')} ${pluralRu(serverModsCatalog.total, 'мод сервера', 'мода сервера', 'модов сервера')}</span>`);
  }
  meta.innerHTML = parts.join('');
}

function setModsTab(tab) {
  modsActiveTab = tab === 'mine' || tab === 'server' ? tab : 'addons';
  $$('[data-mods-tab]').forEach((btn) => {
    btn.setAttribute('aria-selected', String(btn.dataset.modsTab === modsActiveTab));
  });
  $('#mods-pane-addons').hidden = modsActiveTab !== 'addons';
  $('#mods-pane-mine').hidden = modsActiveTab !== 'mine';
  $('#mods-pane-server').hidden = modsActiveTab !== 'server';
  if (modsActiveTab === 'server') {
    loadServerModsCatalog();
    renderServerMods();
  }
  const scroller = $('#mods-scroll');
  if (scroller) scroller.scrollTop = 0;
}

function renderOptimumCardFooter(item) {
  const opt = item.optStatus;
  if (optimumBusy) {
    return `<button type="button" class="btn btn-sm btn-ghost" disabled>Установка…</button>`;
  }
  if (opt?.unsupportedReason && !opt.installed) {
    return `<button type="button" class="btn btn-sm btn-ghost" disabled title="${escapeHtml(opt.unsupportedReason)}">Недоступно</button>`;
  }
  if (!opt?.installed) {
    return `<button type="button" class="btn btn-sm btn-primary" data-install-optimum>Установить</button>`;
  }
  if (opt.needsReinstall) {
    return `<div class="addon-card-actions">
      <button type="button" class="btn btn-sm btn-primary" data-install-optimum>Переустановить</button>
    </div>`;
  }
  const toggleBtn = opt.enabled
    ? `<button type="button" class="btn btn-sm btn-active" data-toggle-optimum="false">Включён</button>`
    : `<button type="button" class="btn btn-sm btn-ghost" data-toggle-optimum="true">Включить</button>`;
  const updateBtn = opt.updateAvailable
    ? `<button type="button" class="btn btn-sm btn-primary" data-install-optimum>Обновить</button>`
    : '';
  return `<div class="addon-card-actions">${updateBtn}${toggleBtn}</div>`;
}

function renderAddonProgress(item) {
  if (item.kind !== 'optimum') return '';
  if (optimumBusy && optimumProgress) {
    const pct = optimumProgress.total > 0
      ? Math.min(100, Math.round((optimumProgress.done / optimumProgress.total) * 100))
      : 100;
    const suffix = optimumProgress.total > 0 ? ` (${pct}%)` : '';
    return `<div class="addon-progress">
      <span class="addon-progress-text">${escapeHtml(optimumProgress.text)}${suffix}</span>
      <div class="addon-progress-bar"><div class="addon-progress-fill" style="width:${pct}%"></div></div>
    </div>`;
  }
  const opt = item.optStatus;
  if (opt?.needsReinstall) {
    return `<p class="addon-hint is-warn">Игра обновилась или сменилась папка — переустановите Optimum.</p>`;
  }
  if (opt?.unsupportedReason && !opt.installed) {
    return `<p class="addon-hint">${escapeHtml(opt.unsupportedReason)}</p>`;
  }
  return '';
}

function renderOptionalMods(optional) {
  optionalModsList = optional;
  const all = buildAllAddons();
  const addonsCount = $('#mods-tab-addons-count');
  if (addonsCount) addonsCount.textContent = String(all.length);
  updateModsHeroMeta();

  const cats = [...new Set(all.map((x) => x.category).filter(Boolean))];
  const catsEl = $('#addons-cats');
  if (catsEl) {
    if (cats.length > 1) {
      catsEl.hidden = false;
      catsEl.innerHTML = [
        `<button type="button" class="smod-cat-chip" data-addon-cat="all" aria-pressed="${addonsCategory === 'all'}">Все <span>${all.length}</span></button>`,
        ...cats.map((c) => {
          const n = all.filter((x) => x.category === c).length;
          return `<button type="button" class="smod-cat-chip" data-addon-cat="${escapeHtml(c)}" aria-pressed="${addonsCategory === c}">${escapeHtml(c)} <span>${n}</span></button>`;
        }),
      ].join('');
    } else {
      addonsCategory = 'all';
      catsEl.hidden = true;
      catsEl.innerHTML = '';
    }
  }

  const visible = addonsCategory === 'all' ? all : all.filter((x) => x.category === addonsCategory);
  $('#optional-mods').innerHTML = visible.map((item) => {
    let footAction;
    if (item.kind === 'optimum') {
      footAction = renderOptimumCardFooter(item);
    } else if (item.kind === 'dotnet') {
      footAction = item.installed
        ? `<button type="button" class="btn btn-sm btn-active" data-toggle-dotnet="false">Включено</button>`
        : `<button type="button" class="btn btn-sm btn-primary" data-toggle-dotnet="true">Включить</button>`;
    } else {
      footAction = `<button type="button" class="btn btn-sm ${item.installed && !item.updateAvailable ? 'btn-ghost' : 'btn-primary'}" data-install-optional="${escapeHtml(item.id)}"${item.installed && !item.updateAvailable ? ' disabled' : ''}>
          ${item.updateAvailable ? 'Обновить' : item.installed ? 'Установлен' : 'Установить'}
        </button>`;
    }
    const artIcon = item.icon
      ? `<img src="${escapeHtml(item.icon)}" alt="" loading="lazy" decoding="async">`
      : wikiSvg(item.kind === 'dotnet' ? 'fa-bolt' : 'fa-star', 'wiki-svg wiki-svg-lg');
    return `
    <article class="smod-card addon-card${item.installed ? ' is-installed' : ''}" data-optional-info="${escapeHtml(item.id)}">
      <div class="smod-card-head">
        <span class="smod-art addon-art">${artIcon}</span>
        <div class="smod-card-titles">
          <span class="smod-title">${escapeHtml(item.name)}</span>
          <span class="smod-sub">${escapeHtml(item.versionLabel)}</span>
        </div>
      </div>
      <p class="smod-desc addon-desc">${escapeHtml(item.description)}</p>
      ${renderAddonProgress(item)}
      <div class="addon-card-foot">
        <button type="button" class="opt-link-btn" data-optional-info="${escapeHtml(item.id)}">Подробнее</button>
        ${footAction}
      </div>
    </article>`;
  }).join('');
}

function openOptionalDetail(id) {
  const item = buildAllAddons().find((x) => x.id === id);
  const modal = $('#mod-detail-modal');
  if (!item || !modal) return;

  const art = $('#mod-detail-art');
  art.className = item.icon ? 'mod-detail-art' : 'mod-detail-art is-opt';
  art.innerHTML = item.icon
    ? `<img src="${escapeHtml(item.icon)}" alt="" decoding="async">`
    : wikiSvg(item.kind === 'dotnet' ? 'fa-bolt' : 'fa-star', 'wiki-svg wiki-svg-lg');

  $('#mod-detail-title').textContent = item.name;
  $('#mod-detail-stats').textContent = `${item.versionLabel} · Только клиент`;
  $('#mod-detail-desc').textContent = item.description;

  const stepsEl = $('#mod-detail-steps');
  if (item.steps && item.steps.length) {
    stepsEl.innerHTML = item.steps.map((s) => `<li>${escapeHtml(s)}</li>`).join('');
    stepsEl.hidden = false;
  } else {
    stepsEl.hidden = true;
    stepsEl.innerHTML = '';
  }

  const tagsEl = $('#mod-detail-tags');
  tagsEl.hidden = true;
  tagsEl.innerHTML = '';

  $('#mod-detail-logs').hidden = !item.showLogsButton;
  const removeBtn = $('#mod-detail-remove');
  if (removeBtn) {
    removeBtn.hidden = !(item.kind === 'optimum' && item.optStatus?.installed);
  }
  const instBtn = $('#mod-detail-install');
  if (instBtn) {
    instBtn.hidden = false;
    delete instBtn.dataset.installOptional;
    delete instBtn.dataset.modalAction;
    if (item.kind === 'optimum') {
      const opt = item.optStatus;
      if (optimumBusy) {
        instBtn.disabled = true;
        instBtn.textContent = 'Установка…';
      } else if (!opt?.installed || opt.needsReinstall || opt.updateAvailable) {
        instBtn.disabled = Boolean(opt?.unsupportedReason && !opt?.installed);
        instBtn.dataset.modalAction = 'install-optimum';
        instBtn.textContent = opt?.needsReinstall ? 'Переустановить' : opt?.updateAvailable ? 'Обновить' : 'Установить';
      } else {
        instBtn.disabled = false;
        instBtn.dataset.modalAction = opt.enabled ? 'disable-optimum' : 'enable-optimum';
        instBtn.textContent = opt.enabled ? 'Выключить' : 'Включить';
      }
    } else if (item.kind === 'dotnet') {
      instBtn.disabled = false;
      instBtn.dataset.modalAction = item.installed ? 'disable-dotnet' : 'enable-dotnet';
      instBtn.textContent = item.installed ? 'Выключить' : 'Включить';
    } else {
      instBtn.dataset.installOptional = item.id;
      instBtn.disabled = Boolean(item.installed && !item.updateAvailable);
      instBtn.textContent = item.updateAvailable ? 'Обновить' : item.installed ? 'Установлен' : 'Установить';
    }
  }
  const extLink = $('#mod-detail-ext');
  if (extLink) {
    if (item.url) {
      extLink.href = item.url;
      extLink.hidden = false;
    } else {
      extLink.hidden = true;
    }
  }
  const link = $('#mod-detail-link');
  if (link) link.hidden = true;

  modal.showModal();
  modal.querySelector('.mod-detail-body')?.focus();
}

function renderUserMods({ mods, scopes, optional }) {
  userModsCount = mods.length;
  const mineCount = $('#mods-tab-mine-count');
  if (mineCount) mineCount.textContent = String(mods.length);
  renderOptionalMods(optional);
  $('#mods-empty').hidden = mods.length > 0;
  const list = $('#mods-list');
  list.hidden = mods.length === 0;
  list.innerHTML = mods.map((mod) => {
    const name = mod.info ? mod.info.name : mod.file;
    const details = mod.info ? [mod.info.version, mod.file].filter(Boolean).join(' · ') : 'Не удалось прочитать описание мода';
    const currentLabel = scopes.find(([id]) => id === mod.scope)?.[1] || mod.scope;
    const options = scopes.map(([id, label]) => `
      <button type="button" class="scope-option" role="option" data-mod-scope-opt="${escapeHtml(id)}" aria-selected="${id === mod.scope}">
        ${escapeHtml(label)}
      </button>`).join('');
    return `
      <div class="setting">
        <div class="setting-text">
          <span class="setting-label">${escapeHtml(name)}</span>
          <span class="setting-hint">${escapeHtml(details)}</span>
          ${mod.inServerBuild ? '<span class="setting-hint mod-warning">Этот мод уже есть в сборке сервера, там игра возьмёт версию сервера.</span>' : ''}
        </div>
        <div class="mod-actions" data-mod-file="${escapeHtml(mod.file)}" data-mod-scope="${escapeHtml(mod.scope)}">
          <div class="scope-dropdown" data-scope-dropdown>
            <button type="button" class="scope-toggle" data-scope-toggle aria-haspopup="listbox" aria-expanded="false" aria-label="Где подключать">
              <span>${escapeHtml(currentLabel)}</span>
              <svg viewBox="0 0 12 12" aria-hidden="true"><path d="M2.5 4.5 6 8l3.5-3.5"/></svg>
            </button>
            <div class="scope-menu" role="listbox" hidden>${options}</div>
          </div>
          <button type="button" class="btn btn-danger" data-mod-remove>Удалить</button>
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
  const done = beginPageLoad('mods', 'Загрузка модов…');
  refreshOptimumStatus(true);
  return userModsAction('list_user_mods').finally(done);
}

function parseServerModsDataObject(html) {
  const marker = 'window.VSMODS_DATA = ';
  const start = html.indexOf(marker);
  if (start === -1) return {};
  const end = html.indexOf('window.VSMODS_LANGUAGE', start);
  if (end === -1) return {};
  const raw = html.slice(start + marker.length, end).trim().replace(/;$/, '');
  const jsonText = raw
    .replace(/^(\s+)([a-z_]+):/gm, '$1"$2":')
    .replace(/\\'/g, "'");
  try {
    return JSON.parse(jsonText);
  } catch {
    return {};
  }
}

function formatModSide(side) {
  const s = (side || '').toLowerCase();
  if (s === 'both') return 'Клиент и сервер';
  if (s === 'server') return 'Только сервер';
  if (s === 'client') return 'Только клиент';
  return side || '';
}

function normalizeModImage(src) {
  if (!src) return '';
  if (src.startsWith('https://') || src.startsWith('http://')) return src;
  if (src.startsWith('/')) return `${SITE}${src}`;
  return '';
}

function parseServerModsHtml(html, offline) {
  const dataById = parseServerModsDataObject(html);
  const doc = new DOMParser().parseFromString(html, 'text/html');
  const groups = [];
  const byId = new Map();
  let total = 0;

  for (const sec of doc.querySelectorAll('.vsm-group')) {
    const title = (sec.dataset.title || sec.querySelector('h3 span')?.textContent || '').trim();
    if (!title) continue;
    const isOwn = sec.classList.contains('is-own');
    const mods = [];
    for (const slot of sec.querySelectorAll('.vsm-slot[data-id]')) {
      const id = slot.dataset.id;
      const meta = dataById[id] || {};
      const imgEl = slot.querySelector('img');
      const padded = Boolean(slot.querySelector('.vsm-slot-art.is-pad'));
      const modTitle = (meta.title || slot.querySelector('.vsm-slot-name')?.textContent || '').trim();
      if (!modTitle) continue;
      const mod = {
        id,
        title: modTitle,
        description: (meta.description || '').trim(),
        image: normalizeModImage(meta.image || imgEl?.getAttribute('src') || ''),
        padded,
        tags: Array.isArray(meta.tags) ? meta.tags.filter(Boolean) : [],
        side: formatModSide(meta.side),
        version: (meta.latest_version || '').trim(),
        downloads: Number(meta.downloads) || 0,
        url: typeof meta.url === 'string' && meta.url.startsWith('https://') ? meta.url : '',
        categoryTitle: title,
        isOwn,
      };
      mods.push(mod);
      byId.set(id, mod);
      total++;
    }
    if (mods.length) groups.push({ id: `cat-${groups.length}`, title, isOwn, mods });
  }

  return groups.length ? { groups, total, byId, offline } : null;
}

async function loadServerModsCatalog(forceRefresh = false) {
  if ((serverModsCatalog && !forceRefresh) || serverModsLoading) return;
  serverModsLoading = true;
  const done = !serverModsCatalog ? beginPageLoad('mods', 'Загрузка каталога модов…') : () => {};
  if (!serverModsCatalog && modsActiveTab === 'server') renderServerMods();
  try {
    const res = await invoke('fetch_server_mods');
    const parsed = parseServerModsHtml(res.html, Boolean(res.offline));
    if (parsed) {
      serverModsCatalog = parsed;
      const badge = $('#mods-tab-server-count');
      if (badge) badge.textContent = String(serverModsCatalog.total);
      updateModsHeroMeta();
    }
  } catch {
    if (!serverModsCatalog) {
      const badge = $('#mods-tab-server-count');
      if (badge) badge.textContent = '—';
    }
  } finally {
    serverModsLoading = false;
    done();
    if (modsActiveTab === 'server') renderServerMods();
  }
}

function renderServerModCard(mod) {
  const initial = (mod.title[0] || '?').toUpperCase();
  return `
    <button type="button" class="smod-card${mod.isOwn ? ' is-own' : ''}" data-smod-id="${escapeHtml(mod.id)}">
      <div class="smod-card-head">
        <span class="smod-art${mod.padded ? ' is-pad' : ''}">
          ${mod.image ? `<img src="${escapeHtml(mod.image)}" alt="" loading="lazy" decoding="async">` : `<span class="smod-monogram" aria-hidden="true">${escapeHtml(initial)}</span>`}
        </span>
        <div class="smod-card-titles">
          ${mod.isOwn ? '<span class="smod-own-badge">ALEGACY</span>' : ''}
          <span class="smod-title">${escapeHtml(mod.title)}</span>
          <span class="smod-sub">${escapeHtml([mod.side, mod.version ? `v${mod.version}` : ''].filter(Boolean).join(' · ') || mod.categoryTitle)}</span>
        </div>
      </div>
      ${mod.description ? `<p class="smod-desc">${escapeHtml(mod.description)}</p>` : ''}
      ${mod.tags.length ? `<div class="smod-tags">${mod.tags.slice(0, 3).map((t) => `<span class="smod-tag">${escapeHtml(t)}</span>`).join('')}</div>` : ''}
    </button>`;
}

function renderServerMods() {
  const catsEl = $('#server-mods-cats');
  const gridEl = $('#server-mods-grid');
  const offlineEl = $('#server-mods-offline');
  if (!gridEl) return;

  if (!serverModsCatalog) {
    if (catsEl) catsEl.innerHTML = '';
    if (offlineEl) offlineEl.hidden = true;
    gridEl.innerHTML = serverModsLoading
      ? '<p class="news-empty">Загружаем каталог модов сервера…</p>'
      : `<div class="mods-empty-card"><p>Каталог модов сервера сейчас недоступен.</p><button type="button" class="btn btn-ghost" id="server-mods-retry">Повторить</button></div>`;
    return;
  }

  if (offlineEl) offlineEl.hidden = !serverModsCatalog.offline;

  const { groups, total } = serverModsCatalog;
  if (catsEl) {
    const chips = [
      `<button type="button" class="smod-cat-chip" data-smod-cat="all" aria-pressed="${serverModsCategory === 'all'}">Все <span>${total}</span></button>`,
      ...groups.map((g) => `<button type="button" class="smod-cat-chip${g.isOwn ? ' is-own' : ''}" data-smod-cat="${escapeHtml(g.id)}" aria-pressed="${serverModsCategory === g.id}">${escapeHtml(g.title)} <span>${g.mods.length}</span></button>`),
    ];
    catsEl.innerHTML = chips.join('');
  }

  const rawQuery = ($('#server-mods-search')?.value || '').trim();
  const q = normSearch(rawQuery);

  const visibleGroups = [];
  let shownCount = 0;
  for (const g of groups) {
    if (serverModsCategory !== 'all' && g.id !== serverModsCategory) continue;
    const matched = q
      ? g.mods.filter((m) => normSearch(`${m.title} ${m.description} ${m.tags.join(' ')} ${g.title}`).includes(q))
      : g.mods;
    if (matched.length) {
      visibleGroups.push({ ...g, mods: matched });
      shownCount += matched.length;
    }
  }

  if (!visibleGroups.length) {
    gridEl.innerHTML = `<div class="mods-empty-card"><p>По запросу «${escapeHtml(rawQuery)}» ничего не найдено.</p></div>`;
    return;
  }

  const summary = q
    ? `<div class="smod-search-summary">Найдено ${pluralRu(shownCount, 'мод', 'мода', 'модов')} по запросу «${escapeHtml(rawQuery)}»</div>`
    : '';

  gridEl.innerHTML = summary + visibleGroups.map((g) => `
    <section class="smod-group${g.isOwn ? ' is-own' : ''}">
      <header class="smod-group-head">
        <h3>${escapeHtml(g.title)}</h3>
        <span class="smod-group-count">${g.mods.length}</span>
      </header>
      <div class="smod-grid">${g.mods.map(renderServerModCard).join('')}</div>
    </section>`).join('');
}

function openModDetail(id) {
  const mod = serverModsCatalog?.byId.get(id);
  const modal = $('#mod-detail-modal');
  if (!mod || !modal) return;

  const art = $('#mod-detail-art');
  art.className = `mod-detail-art${mod.padded ? ' is-pad' : ''}`;
  const initial = (mod.title[0] || '?').toUpperCase();
  art.innerHTML = mod.image
    ? `<img src="${escapeHtml(mod.image)}" alt="">`
    : `<span class="smod-monogram" aria-hidden="true">${escapeHtml(initial)}</span>`;

  $('#mod-detail-title').textContent = mod.title;

  const stats = [mod.categoryTitle];
  if (mod.side) stats.push(mod.side);
  if (mod.version) stats.push(`v${mod.version}`);
  if (mod.downloads > 0) stats.push(`${mod.downloads.toLocaleString('ru-RU')} скачиваний`);
  $('#mod-detail-stats').textContent = stats.filter(Boolean).join(' · ');

  $('#mod-detail-desc').textContent = mod.description || 'Описание отсутствует.';

  const stepsEl = $('#mod-detail-steps');
  if (stepsEl) {
    stepsEl.hidden = true;
    stepsEl.innerHTML = '';
  }
  const logsBtn = $('#mod-detail-logs');
  if (logsBtn) logsBtn.hidden = true;
  const removeBtn = $('#mod-detail-remove');
  if (removeBtn) removeBtn.hidden = true;
  const instBtn = $('#mod-detail-install');
  if (instBtn) instBtn.hidden = true;

  const tagsEl = $('#mod-detail-tags');
  tagsEl.innerHTML = mod.tags.map((t) => `<span class="smod-tag">${escapeHtml(t)}</span>`).join('');
  tagsEl.hidden = mod.tags.length === 0;

  const extLink = $('#mod-detail-ext');
  if (extLink) extLink.hidden = true;

  const link = $('#mod-detail-link');
  if (mod.url) {
    link.href = mod.url;
    link.hidden = false;
  } else {
    link.hidden = true;
  }

  modal.showModal();
  modal.querySelector('.mod-detail-body')?.focus();
}

$('#page-mods').addEventListener('click', (e) => {
  const tab = e.target.closest('[data-mods-tab]');
  if (tab) {
    setModsTab(tab.dataset.modsTab);
    return;
  }
  const addonCat = e.target.closest('[data-addon-cat]');
  if (addonCat) {
    addonsCategory = addonCat.dataset.addonCat;
    renderOptionalMods(optionalModsList);
    return;
  }
  const catChip = e.target.closest('[data-smod-cat]');
  if (catChip) {
    serverModsCategory = catChip.dataset.smodCat;
    renderServerMods();
    return;
  }
  const card = e.target.closest('[data-smod-id]');
  if (card) {
    openModDetail(card.dataset.smodId);
    return;
  }
  if (e.target.closest('#server-mods-retry')) {
    serverModsCatalog = null;
    loadServerModsCatalog();
  }
});

$('#server-mods-search')?.addEventListener('input', renderServerMods);
$('#mod-detail-close')?.addEventListener('click', () => $('#mod-detail-modal').close());
$('#mod-detail-dismiss')?.addEventListener('click', () => $('#mod-detail-modal').close());
$('#mod-detail-logs')?.addEventListener('click', () => {
  invoke('open_logs_folder').catch((error) => toast(error.message || String(error)));
});
$('#mod-detail-remove')?.addEventListener('click', async () => {
  $('#mod-detail-modal').close();
  await removeOptimumFlow();
});
$('#mod-detail-install')?.addEventListener('click', async (e) => {
  const action = e.currentTarget.dataset.modalAction;
  if (action === 'install-optimum') {
    $('#mod-detail-modal').close();
    await installOptimumFlow();
    return;
  }
  if (action === 'enable-optimum' || action === 'disable-optimum') {
    $('#mod-detail-modal').close();
    await toggleOptimumFlow(action === 'enable-optimum');
    return;
  }
  if (action === 'enable-dotnet' || action === 'disable-dotnet') {
    const enable = action === 'enable-dotnet';
    const ok = await call('update_settings', { patch: { dotnetPerf: enable } });
    if (ok) {
      renderOptionalMods(optionalModsList);
      toast(enable ? 'Alegacy Boost включён' : 'Alegacy Boost выключен');
    }
    $('#mod-detail-modal').close();
    return;
  }
  const id = e.currentTarget.dataset.installOptional;
  if (!id) return;
  await userModsAction('install_optional_mod', { id });
  $('#mod-detail-modal').close();
});
$('#mod-detail-modal')?.addEventListener('click', (e) => {
  if (e.target === e.currentTarget) e.currentTarget.close();
});
for (const el of [$('#mod-detail-link'), $('#mod-detail-ext')]) {
  el?.addEventListener('click', (e) => {
    e.preventDefault();
    if (e.currentTarget.href && e.currentTarget.href.startsWith('https://')) {
      invoke('open_url', { url: e.currentTarget.href }).catch((err) => toast(err.message || String(err)));
    }
  });
}

$('#mods-add').addEventListener('click', () => userModsAction('add_user_mod'));
$('#optional-mods').addEventListener('click', async (e) => {
  const optInstall = e.target.closest('[data-install-optimum]');
  if (optInstall) {
    installOptimumFlow();
    return;
  }
  const optToggle = e.target.closest('[data-toggle-optimum]');
  if (optToggle) {
    toggleOptimumFlow(optToggle.dataset.toggleOptimum === 'true');
    return;
  }
  const dotnetToggle = e.target.closest('[data-toggle-dotnet]');
  if (dotnetToggle) {
    const enable = dotnetToggle.dataset.toggleDotnet === 'true';
    const ok = await call('update_settings', { patch: { dotnetPerf: enable } });
    if (ok) {
      renderOptionalMods(optionalModsList);
      toast(enable ? 'Alegacy Boost включён' : 'Alegacy Boost выключен');
    }
    return;
  }
  const install = e.target.closest('[data-install-optional]');
  if (install) {
    userModsAction('install_optional_mod', { id: install.dataset.installOptional });
    return;
  }
  const info = e.target.closest('[data-optional-info]');
  if (info) openOptionalDetail(info.dataset.optionalInfo);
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
function closeScopeMenus(except = null) {
  for (const dd of document.querySelectorAll('[data-scope-dropdown]')) {
    if (dd === except) continue;
    const btn = dd.querySelector('[data-scope-toggle]');
    const menu = dd.querySelector('.scope-menu');
    if (btn) btn.setAttribute('aria-expanded', 'false');
    if (menu) menu.hidden = true;
  }
}

document.addEventListener('click', (e) => {
  if (!e.target.closest('[data-scope-dropdown]')) closeScopeMenus();
});
document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape') closeScopeMenus();
});

$('#mods-list').addEventListener('click', async (e) => {
  const toggle = e.target.closest('[data-scope-toggle]');
  if (toggle) {
    const dd = toggle.closest('[data-scope-dropdown]');
    const menu = dd.querySelector('.scope-menu');
    const open = menu.hidden;
    closeScopeMenus(open ? dd : null);
    menu.hidden = !open;
    toggle.setAttribute('aria-expanded', String(open));
    return;
  }
  const opt = e.target.closest('[data-mod-scope-opt]');
  if (opt) {
    const row = opt.closest('.mod-actions');
    const to = opt.dataset.modScopeOpt;
    closeScopeMenus();
    if (to && to !== row.dataset.modScope) {
      userModsAction('move_user_mod', { file: row.dataset.modFile, from: row.dataset.modScope, to });
    }
    return;
  }
  if (!e.target.matches('[data-mod-remove]')) return;
  closeScopeMenus();
  const row = e.target.closest('.mod-actions');
  const ok = await confirmAction({ title: 'Удалить мод?', text: `Файл ${row.dataset.modFile} будет удалён.`, ok: 'Удалить' });
  if (ok) userModsAction('remove_user_mod', { file: row.dataset.modFile, scope: row.dataset.modScope });
});

/* ---------- Вики ---------- */

let wikiCategories = null;
let wikiLoading = false;
let wikiPageSlug = null;
let wikiTocObserver = null;
const wikiPages = new Map();

const WIKI_NPC_AVATARS = new Set([
  'bosshunter', 'desert-priest', 'herald', 'innkeeper',
  'moonweaver', 'priest', 'treasurer', 'trial-warden', 'warlord',
]);

const WIKI_CAT_BANNERS = new Set([
  'quests', 'pve', 'items', 'creatures', 'runes', 'achievements', 'books', 'misc',
]);

/* Встроенные SVG-иконки вместо FontAwesome (без внешних шрифтов и CDN). */
const WIKI_ICONS = {
  'fa-scroll': '<path d="M8 3h10a3 3 0 0 1 3 3v2h-3V6H8a2 2 0 0 0-2 2v10a3 3 0 0 1-3 3h11a3 3 0 0 0 3-3V8"/><path d="M5 18a2 2 0 0 1 2 2H4a2 2 0 0 1 1-2z"/><path d="M9 10h6M9 14h4"/>',
  'fa-dungeon': '<path d="M4 21V9a8 8 0 0 1 16 0v12"/><path d="M9 21v-6a3 3 0 0 1 6 0v6"/><path d="M2 21h20"/>',
  'fa-gem': '<path d="M6 3h12l4 6-10 12L2 9l4-6z"/><path d="M2 9h20M12 21 8 9l4-6 4 6-4 12z"/>',
  'fa-dragon': '<path d="M12 3c4 0 7 3 7 7 0 5-4 8-7 11-3-3-7-6-7-11 0-4 3-7 7-7z"/><circle cx="9.5" cy="10" r="1"/><circle cx="14.5" cy="10" r="1"/>',
  'fa-magic': '<path d="m15 4 5 5L8 21l-5-5L15 4z"/><path d="M12 7l5 5M4 4l1 2 2 1-2 1-1 2-1-2-2-1 2-1 1-2z"/>',
  'fa-trophy': '<path d="M8 21h8M12 17v4M7 4h10v5a5 5 0 0 1-10 0V4z"/><path d="M7 6H4v2a3 3 0 0 0 3 3M17 6h3v2a3 3 0 0 1-3 3"/>',
  'fa-book': '<path d="M4 19.5A2.5 2.5 0 0 1 6.5 17H20"/><path d="M6.5 2H20v20H6.5A2.5 2.5 0 0 1 4 19.5v-15A2.5 2.5 0 0 1 6.5 2z"/>',
  'fa-compass': '<circle cx="12" cy="12" r="9"/><polygon points="16 8 14 14 8 16 10 10 16 8"/>',
  'fa-bone': '<path d="M17 10c.7-.7 1.7 0 2.5-.7a2.5 2.5 0 1 0-3.5-3.5c-.7.8 0 1.8-.7 2.5l-7 7c-.7.7-1.7 0-2.5.7a2.5 2.5 0 1 0 3.5 3.5c.7-.8 0-1.8.7-2.5l7-7z"/>',
  'fa-ankh': '<circle cx="12" cy="7" r="3.5"/><path d="M12 10.5V21M8 14h8"/>',
  'fa-meteor': '<path d="M19 5 9 15"/><circle cx="8" cy="16" r="4"/><path d="M14 4l-3 3M20 10l-3 3"/>',
  'fa-gamepad': '<rect x="3" y="7" width="18" height="10" rx="4"/><path d="M7 12h4M9 10v4"/><circle cx="15.5" cy="11" r="0.8"/><circle cx="17.5" cy="13" r="0.8"/>',
  'fa-server': '<rect x="3" y="4" width="18" height="6" rx="1.5"/><rect x="3" y="14" width="18" height="6" rx="1.5"/><circle cx="7" cy="7" r="0.8"/><circle cx="7" cy="17" r="0.8"/>',
  'fa-arrow-right': '<path d="M5 12h14M13 6l6 6-6 6"/>',
  'fa-triangle-exclamation': '<path d="M12 3 2 20h20L12 3z"/><path d="M12 9v5M12 17h.01"/>',
  'fa-circle-info': '<circle cx="12" cy="12" r="9"/><path d="M12 11v5M12 8h.01"/>',
  'fa-info-circle': '<circle cx="12" cy="12" r="9"/><path d="M12 11v5M12 8h.01"/>',
  'fa-lightbulb': '<path d="M9 18h6M10 21h4M12 3a6 6 0 0 0-4 10.5c.7.6 1 1.5 1 2.5h6c0-1 .3-1.9 1-2.5A6 6 0 0 0 12 3z"/>',
  'fa-map-marker-alt': '<path d="M12 21s-6-5.3-6-10a6 6 0 1 1 12 0c0 4.7-6 10-6 10z"/><circle cx="12" cy="11" r="2"/>',
  'fa-heart': '<path d="M12 20s-7-4.5-9-9a5 5 0 0 1 9-3 5 5 0 0 1 9 3c-2 4.5-9 9-9 9z"/>',
  'fa-heart-pulse': '<path d="M12 20s-7-4.5-9-9a5 5 0 0 1 9-3 5 5 0 0 1 9 3c-2 4.5-9 9-9 9z"/><path d="M7 12h2l1.5-2.5L13 14l1.5-2H17"/>',
  'fa-shield-halved': '<path d="M12 3 4 6v6c0 5 3.5 8.5 8 10 4.5-1.5 8-5 8-10V6l-8-3z"/>',
  'fa-khanda': '<path d="M5 19 19 5M14 5h5v5M5 5l6 6M13 13l6 6"/>',
  'fa-crosshairs': '<circle cx="12" cy="12" r="7"/><path d="M12 2v4M12 18v4M2 12h4M18 12h4"/>',
  'fa-bullseye': '<circle cx="12" cy="12" r="8"/><circle cx="12" cy="12" r="4"/><circle cx="12" cy="12" r="1"/>',
  'fa-skull': '<circle cx="12" cy="10" r="6"/><path d="M9 16v3h6v-3M10 10h.01M14 10h.01"/>',
  'fa-clock': '<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>',
  'fa-utensils': '<path d="M6 3v7a2 2 0 0 0 4 0V3M8 12v9M16 3v18M16 3a4 4 0 0 1 3 4v4h-3"/>',
  'fa-hammer': '<path d="m14 4 6 6-2 2-6-6 2-2zM4 20l9-9"/>',
  'fa-gauge-high': '<path d="M4 17a8 8 0 1 1 16 0"/><path d="m12 14 4-4"/>',
  'fa-person-walking': '<circle cx="12" cy="5" r="2"/><path d="m9 21 2-6 3 2v4M7 13l3-3 3 1 3 2"/>',
  'fa-arrows-left-right': '<path d="M4 12h16M8 8l-4 4 4 4M16 8l4 4-4 4"/>',
  'fa-arrow-up': '<path d="M12 19V5M6 11l6-6 6 6"/>',
  'fa-arrow-up-from-bracket': '<path d="M12 15V4M7 9l5-5 5 5M4 17v2a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-2"/>',
  'fa-user': '<circle cx="12" cy="8" r="4"/><path d="M5 20a7 7 0 0 1 14 0"/>',
  'fa-cube': '<path d="M12 2 3 7v10l9 5 9-5V7l-9-5z"/><path d="M3 7l9 5 9-5M12 12v10"/>',
  'fa-star': '<polygon points="12 2 15.1 8.3 22 9.3 17 14.1 18.2 21 12 17.7 5.8 21 7 14.1 2 9.3 8.9 8.3 12 2"/>',
  'fa-bolt': '<polygon points="13 2 3 14 12 14 11 22 21 10 12 10 13 2"/>',
  'fa-file-alt': '<path d="M6 3h9l4 4v14H6V3z"/><path d="M9 12h6M9 16h4"/>',
  'fa-home': '<path d="M3 10.5 12 3l9 7.5"/><path d="M5 9.5V20h14V9.5"/><path d="M9.5 20v-6h5v6"/>',
  'fa-handshake': '<path d="M11 17a2 2 0 0 1-2.8 0L4 12.8a2 2 0 0 1 0-2.8l2-2a2 2 0 0 1 2.8 0L12 11l3.2-3a2 2 0 0 1 2.8 0l2 2a2 2 0 0 1 0 2.8L15.8 17a2 2 0 0 1-2.8 0L11 15"/>',
  'fa-shield': '<path d="M12 3 4 6v6c0 5 3.5 8.5 8 10 4.5-1.5 8-5 8-10V6l-8-3z"/>',
  'fa-balance-scale': '<path d="M12 3v18M5 7h14M7 7 4 14h6L7 7zm10 0-3 7h6l-3-7zM8 21h8"/>',
  'fa-chess-rook': '<path d="M6 20h12M7 20l1-10h8l1 10M6 10h12V4h-2.5v2.5h-2.5V4h-2v2.5H8.5V4H6v6z"/>',
  'fa-layer-group': '<polygon points="12 3 2 8 12 13 22 8 12 3"/><polyline points="2 13 12 18 22 13"/><polyline points="2 18 12 23 22 18"/>',
};

function wikiSvg(iconSpec, cls = 'wiki-svg') {
  const key = (iconSpec || '').split(/\s+/).find((c) => WIKI_ICONS[c]) || 'fa-file-alt';
  return `<svg class="${cls}" viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${WIKI_ICONS[key]}</svg>`;
}

const bySort = (a, b) => a.sort - b.sort;

function wikiCategoryBySlug(slug) {
  return wikiCategories?.find((c) => c.slug === slug) || null;
}

function wikiRootCategory(catSlug) {
  let cur = wikiCategoryBySlug(catSlug);
  while (cur && cur.parentSlug) {
    const parent = wikiCategoryBySlug(cur.parentSlug);
    if (!parent) break;
    cur = parent;
  }
  return cur;
}

function wikiCategoryTotalPages(cat) {
  const own = cat.pages?.length || 0;
  const kids = (wikiCategories || []).filter((c) => c.parentSlug === cat.slug);
  return own + kids.reduce((sum, child) => sum + wikiCategoryTotalPages(child), 0);
}

function wikiFirstPageSlug(cat) {
  const own = [...(cat.pages || [])].sort(bySort);
  if (own.length) return own[0].slug;
  const kids = (wikiCategories || []).filter((c) => c.parentSlug === cat.slug).sort(bySort);
  for (const child of kids) {
    const slug = wikiFirstPageSlug(child);
    if (slug) return slug;
  }
  return null;
}

function pluralPages(n) {
  const m10 = n % 10;
  const m100 = n % 100;
  if (m10 === 1 && m100 !== 11) return `${n} страница`;
  if (m10 >= 2 && m10 <= 4 && (m100 < 12 || m100 > 14)) return `${n} страницы`;
  return `${n} страниц`;
}

function wikiLink(page, catName) {
  const current = page.slug === wikiPageSlug ? ' aria-current="true"' : '';
  const sub = catName ? `<span class="wiki-link-cat">${escapeHtml(catName)}</span>` : '';
  return `<button class="wiki-link" data-wiki-page="${escapeHtml(page.slug)}"${current}><span>${escapeHtml(page.title)}</span>${sub}</button>`;
}

function wikiBranch(category) {
  const children = wikiCategories.filter((c) => c.parentSlug === category.slug).sort(bySort);
  const pages = [...category.pages].sort(bySort);
  const hasCurrent = (c) => c.pages.some((p) => p.slug === wikiPageSlug)
    || wikiCategories.filter((x) => x.parentSlug === c.slug).some(hasCurrent);
  const isRoot = !category.parentSlug;
  return `
    <details class="wiki-category${isRoot ? ' is-root' : ' is-child'}"${hasCurrent(category) ? ' open' : ''}>
      <summary>
        <span class="wiki-cat-icon">${wikiSvg(category.icon)}</span>
        <span class="wiki-cat-name">${escapeHtml(category.name)}</span>
      </summary>
      <div class="wiki-cat-children">
        ${children.map(wikiBranch).join('')}
        ${pages.map((p) => wikiLink(p)).join('')}
      </div>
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
    const found = wikiCategories.flatMap((c) =>
      c.pages
        .filter((p) => p.title.toLowerCase().includes(query) || c.name.toLowerCase().includes(query))
        .map((p) => ({ page: p, catName: c.name }))
    );
    host.innerHTML = found.map(({ page, catName }) => wikiLink(page, catName)).join('') || '<p class="news-empty">Ничего не найдено.</p>';
    return;
  }
  host.innerHTML = wikiCategories.filter((c) => !c.parentSlug).sort(bySort).map(wikiBranch).join('');
}

function renderWikiHome() {
  const grid = $('#wiki-cat-grid');
  const results = $('#wiki-home-results');
  if (!wikiCategories) {
    results.hidden = true;
    grid.innerHTML = `<p class="news-empty">${wikiLoading ? 'Загружаем разделы вики…' : 'Вики сейчас недоступна.'}</p>`;
    return;
  }

  const query = ($('#wiki-home-search')?.value || '').trim().toLowerCase();
  if (query) {
    const matches = wikiCategories.flatMap((c) =>
      c.pages
        .filter((p) =>
          p.title.toLowerCase().includes(query)
          || c.name.toLowerCase().includes(query)
          || (c.description || '').toLowerCase().includes(query)
        )
        .map((p) => ({ page: p, cat: c }))
    );
    results.hidden = false;
    results.innerHTML = matches.length
      ? `<div class="wiki-results-head">Найдено статей: ${matches.length}</div>
         <div class="wiki-results-grid">${matches.slice(0, 30).map(({ page, cat }) => `
           <button class="wiki-result-card" data-wiki-page="${escapeHtml(page.slug)}">
             <span class="wiki-result-cat">${wikiSvg(cat.icon)} ${escapeHtml(cat.name)}</span>
             <span class="wiki-result-title">${escapeHtml(page.title)}</span>
           </button>`).join('')}</div>`
      : '<p class="news-empty">По вашему запросу ничего не найдено.</p>';
  } else {
    results.hidden = true;
    results.innerHTML = '';
  }

  const roots = wikiCategories.filter((c) => !c.parentSlug).sort(bySort);
  grid.innerHTML = roots.map((cat) => {
    const count = wikiCategoryTotalPages(cat);
    const firstSlug = wikiFirstPageSlug(cat);
    const imgUrl = WIKI_CAT_BANNERS.has(cat.slug) ? `${SITE}/uploads/wiki/categories/${cat.slug}-384.webp` : '';
    return `
      <button class="wiki-cat-card" data-wiki-cat="${escapeHtml(cat.slug)}" data-wiki-first="${escapeHtml(firstSlug || '')}">
        ${imgUrl ? `<span class="wiki-cat-media"><img class="wiki-cat-bg" src="${escapeHtml(imgUrl)}" alt="" loading="lazy" decoding="async"></span>` : ''}
        <div class="wiki-cat-overlay">
          <div class="wiki-cat-card-title">${wikiSvg(cat.icon, 'wiki-svg wiki-svg-lg')}<span>${escapeHtml(cat.name)}</span></div>
          ${cat.description ? `<p class="wiki-cat-card-desc">${escapeHtml(cat.description)}</p>` : ''}
          <span class="wiki-cat-badge">${wikiSvg('fa-file-alt')} ${pluralPages(count)}</span>
        </div>
      </button>`;
  }).join('');
}

function showWikiHome() {
  wikiPageSlug = null;
  if (wikiTocObserver) {
    wikiTocObserver.disconnect();
    wikiTocObserver = null;
  }
  $('#wiki-home').hidden = false;
  $('#wiki-reader').hidden = true;
  renderWikiHome();
  $('#wiki-home').scrollTop = 0;
}

async function loadWiki(forceRefresh = false) {
  if ((wikiCategories && !forceRefresh) || wikiLoading) {
    if (!wikiPageSlug && wikiCategories) showWikiHome();
    return;
  }
  wikiLoading = true;
  const done = !wikiCategories ? beginPageLoad('wiki', 'Загрузка вики…') : () => {};
  if (!wikiCategories) {
    renderWikiHome();
    renderWikiTree();
  }
  try {
    const fresh = (await invoke('fetch_wiki_index')).categories;
    if (Array.isArray(fresh) && fresh.length) wikiCategories = fresh;
  } catch {
    // Следующая попытка будет при новом открытии вкладки.
  }
  wikiLoading = false;
  done();
  if (document.body.dataset.page === 'wiki') {
    renderWikiTree();
    if (!wikiPageSlug) showWikiHome();
  }
}

function replaceWikiFaIcons(root) {
  for (const el of root.querySelectorAll('i[class*="fa-"]')) {
    const tpl = document.createElement('template');
    tpl.innerHTML = wikiSvg(el.className, 'wiki-svg wiki-inline-svg');
    el.replaceWith(tpl.content.firstChild);
  }
}

function enhanceWikiDialogues(root, page) {
  const npcAvatar = WIKI_NPC_AVATARS.has(page.slug) ? `${SITE}/uploads/wiki/npcs/${page.slug}.webp` : null;
  const playerAvatar = `${SITE}/uploads/wiki/player.webp`;

  const blocks = [...root.querySelectorAll(':scope > .wiki-dialogue')];
  let idx = 0;
  while (idx < blocks.length) {
    const thread = document.createElement('div');
    thread.className = 'wiki-dlg-thread';
    const first = blocks[idx];
    first.before(thread);

    let cur = first;
    while (cur && cur.classList && cur.classList.contains('wiki-dialogue')) {
      const next = cur.nextElementSibling;
      for (const q of cur.querySelectorAll('.dlg-q')) {
        const icon = q.querySelector('.wiki-svg');
        const ava = document.createElement('img');
        ava.className = 'dlg-avatar dlg-avatar-player';
        ava.src = playerAvatar;
        ava.alt = '';
        ava.loading = 'lazy';
        ava.decoding = 'async';
        if (icon) icon.replaceWith(ava);
        else q.prepend(ava);
      }
      for (const a of cur.querySelectorAll('.dlg-a')) {
        if (npcAvatar) {
          const ava = document.createElement('img');
          ava.className = 'dlg-avatar dlg-avatar-npc';
          ava.src = npcAvatar;
          ava.alt = page.title || '';
          ava.loading = 'lazy';
          ava.decoding = 'async';
          a.prepend(ava);
        }
        const bubble = a.querySelector('.dlg-bubble-a');
        if (bubble && page.title) {
          const speaker = document.createElement('div');
          speaker.className = 'dlg-speaker';
          speaker.textContent = page.title;
          bubble.prepend(speaker);
        }
      }
      thread.append(cur);
      cur = next;
    }
    while (idx < blocks.length && blocks[idx].parentElement === thread) idx++;
  }
}

function enhanceWikiTables(root) {
  for (const wrap of root.querySelectorAll('.table-scroll')) {
    wrap.setAttribute('tabindex', '0');
    wrap.setAttribute('role', 'region');
    wrap.setAttribute('aria-label', 'Таблица');

    const table = wrap.querySelector('table');
    if (!table) continue;
    const rows = [...table.querySelectorAll('tr')];
    if (rows.length >= 2 && rows.length <= 5) {
      const headers = [...rows[0].querySelectorAll('th')].map((th) => th.textContent.trim().toLowerCase());
      if (headers.length === 2 && headers[0] === 'параметр' && headers[1] === 'значение') {
        const kpis = rows.slice(1).map((tr) => {
          const cells = tr.querySelectorAll('td');
          return cells.length === 2
            ? { label: cells[0].textContent.trim(), value: cells[1].textContent.trim() }
            : null;
        }).filter(Boolean);
        if (kpis.length === rows.length - 1 && kpis.every((k) => k.value.length <= 28)) {
          const kpiRow = document.createElement('div');
          kpiRow.className = 'wiki-kpi-row';
          kpiRow.innerHTML = kpis.map((k) => `
            <div class="wiki-kpi">
              <span class="wiki-kpi-label">${escapeHtml(k.label)}</span>
              <span class="wiki-kpi-value">${escapeHtml(k.value)}</span>
            </div>`).join('');
          wrap.replaceWith(kpiRow);
        }
      }
    }
  }
}

function setupWikiToc(body, page) {
  if (wikiTocObserver) {
    wikiTocObserver.disconnect();
    wikiTocObserver = null;
  }
  const rail = $('#wiki-toc-rail');
  const list = $('#wiki-toc-list');
  const grid = $('#wiki-reader-grid');
  const headings = [...body.querySelectorAll('h2, h3')];
  const tocItems = (Array.isArray(page.toc) && page.toc.length > 0)
    ? page.toc
    : headings.map((h, i) => ({ id: `section-${i + 1}`, level: Number(h.tagName[1]), text: h.textContent.trim() }));

  if (tocItems.length < 2 || headings.length === 0) {
    rail.hidden = true;
    grid.classList.add('no-toc');
    list.innerHTML = '';
    return;
  }

  headings.forEach((h, i) => {
    const id = tocItems[i]?.id || `wiki-sec-${i + 1}`;
    h.dataset.tocId = id;
  });

  rail.hidden = false;
  grid.classList.remove('no-toc');
  list.innerHTML = tocItems.map((item, i) => {
    const lvl = item.level >= 3 ? ' is-sub' : '';
    const active = i === 0 ? ' aria-current="true"' : '';
    return `<button class="wiki-toc-link${lvl}" data-toc-target="${escapeHtml(item.id)}"${active}>${escapeHtml(item.text)}</button>`;
  }).join('');

  const scrollBox = $('#wiki-reader');
  const setActive = (id) => {
    for (const btn of list.querySelectorAll('.wiki-toc-link')) {
      btn.setAttribute('aria-current', btn.dataset.tocTarget === id ? 'true' : 'false');
    }
  };

  if ('IntersectionObserver' in window) {
    wikiTocObserver = new IntersectionObserver((entries) => {
      const visible = entries
        .filter((e) => e.isIntersecting)
        .sort((a, b) => a.boundingClientRect.top - b.boundingClientRect.top);
      if (visible.length) setActive(visible[0].target.dataset.tocId);
    }, { root: scrollBox, rootMargin: '-10% 0px -70% 0px', threshold: 0 });
    headings.forEach((h) => wikiTocObserver.observe(h));
  }
}

function estimateReadMinutes(html) {
  const words = (html || '').replace(/<[^>]+>/g, ' ').trim().split(/\s+/).filter(Boolean).length;
  return Math.max(1, Math.round(words / 180));
}

function formatWikiDate(ts) {
  if (!ts) return '';
  try {
    return new Date(ts * 1000).toLocaleDateString('ru-RU', { day: 'numeric', month: 'short', year: 'numeric' });
  } catch {
    return '';
  }
}

function renderWikiPage(page) {
  const site = `${SITE}/wiki/?c=${encodeURIComponent(page.catSlug)}&p=${encodeURIComponent(page.slug)}`;
  const rootCat = wikiRootCategory(page.catSlug);
  const bannerSlug = rootCat && WIKI_CAT_BANNERS.has(rootCat.slug) ? rootCat.slug : null;
  const bannerUrl = bannerSlug ? `${SITE}/uploads/wiki/categories/${bannerSlug}-wide.webp` : `${SITE}/uploads/wiki/cover-960.webp`;
  const readMins = estimateReadMinutes(page.contentHtml);
  const tocCount = Array.isArray(page.toc) ? page.toc.filter((t) => t.level <= 2).length : 0;
  const updatedStr = formatWikiDate(page.updated);

  const hero = $('#wiki-hero');
  hero.innerHTML = `
    <img class="wiki-hero-bg" src="${escapeHtml(bannerUrl)}" alt="" decoding="async">
    <div class="wiki-hero-inner">
      <div class="wiki-breadcrumbs">
        <button class="wiki-crumb-btn" id="wiki-crumb-home" type="button">Вики</button>
        ${rootCat && rootCat.slug !== page.catSlug ? `<span class="wiki-crumb-sep">✦</span><span>${escapeHtml(rootCat.name)}</span>` : ''}
        <span class="wiki-crumb-sep">✦</span>
        <span>${escapeHtml(page.catName || '')}</span>
      </div>
      <h1 class="wiki-hero-title">${escapeHtml(page.title)}</h1>
      <div class="wiki-hero-meta">
        ${tocCount > 1 ? `<span>${tocCount} разд.</span>` : ''}
        <span>~${readMins} мин чтения</span>
        ${page.views ? `<span>${page.views} просм.</span>` : ''}
        ${updatedStr ? `<span>Обновлено: ${escapeHtml(updatedStr)}</span>` : ''}
      </div>
    </div>
    <a class="btn btn-ghost wiki-hero-ext article-site-link" href="${escapeHtml(site)}">На сайте ↗</a>`;

  const stepCard = (target, label, dir) => (target
    ? `<button class="wiki-nav-card is-${dir}" data-wiki-page="${escapeHtml(target.slug)}">
         <span class="wiki-nav-label">${label}</span>
         <span class="wiki-nav-title">${escapeHtml(target.title)}</span>
       </button>`
    : '<div class="wiki-nav-spacer"></div>');

  const el = $('#wiki-article');
  el.innerHTML = `
    <div class="article-body wiki-body" id="wiki-body"></div>
    ${(page.prev || page.next) ? `<div class="wiki-nav-cards">${stepCard(page.prev, '← Предыдущая', 'prev')}${stepCard(page.next, 'Следующая →', 'next')}</div>` : ''}`;

  const body = $('#wiki-body');
  copyArticleNodes(new DOMParser().parseFromString(page.contentHtml || '', 'text/html').body, body, { wiki: true });
  replaceWikiFaIcons(body);
  enhanceWikiDialogues(body, page);
  enhanceWikiTables(body);
  setupWikiToc(body, page);

  $('#wiki-reader').scrollTop = 0;
}

async function openWikiPage(slug) {
  const wasReaderOpen = !$('#wiki-reader').hidden;
  wikiPageSlug = slug;
  if (document.body.dataset.page !== 'wiki') showPage('wiki');
  $('#wiki-home').hidden = true;
  $('#wiki-reader').hidden = false;
  renderWikiTree();
  const el = $('#wiki-article');
  const cached = wikiPages.get(slug);
  if (cached) {
    renderWikiPage(cached);
    return;
  }
  if (!wasReaderOpen) {
    $('#wiki-hero').innerHTML = '';
    el.innerHTML = '';
    $('#wiki-toc-rail').hidden = true;
  }
  const done = beginPageLoad('wiki', 'Загрузка статьи…');
  try {
    const page = await invoke('fetch_wiki_page', { slug });
    wikiPages.set(slug, page);
    if (wikiPageSlug === slug) renderWikiPage(page);
  } catch {
    if (wikiPageSlug === slug) el.innerHTML = '<p class="news-empty">Не удалось загрузить статью.</p>';
  } finally {
    done();
  }
}

$('#wiki-search').addEventListener('input', renderWikiTree);
$('#wiki-home-search').addEventListener('input', renderWikiHome);
$('#wiki-home-btn').addEventListener('click', showWikiHome);
$('#page-wiki').addEventListener('click', (e) => {
  if (e.target.closest('#wiki-crumb-home')) {
    showWikiHome();
    return;
  }
  const catBtn = e.target.closest('[data-wiki-cat]');
  if (catBtn && catBtn.dataset.wikiFirst) {
    openWikiPage(catBtn.dataset.wikiFirst);
    return;
  }
  const tocBtn = e.target.closest('[data-toc-target]');
  if (tocBtn) {
    const target = $('#wiki-body')?.querySelector(`[data-toc-id="${CSS.escape(tocBtn.dataset.tocTarget)}"]`);
    if (target) target.scrollIntoView({ behavior: 'smooth', block: 'start' });
    return;
  }
  const link = e.target.closest('[data-wiki-page]');
  if (link) {
    openWikiPage(link.dataset.wikiPage);
    return;
  }
  const ext = e.target.closest('.wiki-hero-ext');
  if (ext) {
    e.preventDefault();
    invoke('open_url', { url: ext.href }).catch((err) => toast(err.message || String(err)));
  }
});

document.addEventListener('keydown', (e) => {
  const page = document.body.dataset.page;
  if (page !== 'wiki' && page !== 'rules' && page !== 'mods') return;
  if (e.key === '/' && document.activeElement?.tagName !== 'INPUT' && document.activeElement?.tagName !== 'TEXTAREA') {
    if (page === 'mods' && modsActiveTab !== 'server') return;
    e.preventDefault();
    if (page === 'wiki') {
      const target = $('#wiki-home').hidden ? $('#wiki-search') : $('#wiki-home-search');
      target?.focus();
    } else if (page === 'rules') {
      $('#rules-search')?.focus();
    } else {
      $('#server-mods-search')?.focus();
    }
  } else if (e.key === 'Escape' && page === 'rules' && document.activeElement === $('#rules-search')) {
    $('#rules-search').value = '';
    $('#rules-search').blur();
    renderRules();
  } else if (e.key === 'Escape' && page === 'mods' && document.activeElement === $('#server-mods-search')) {
    $('#server-mods-search').value = '';
    $('#server-mods-search').blur();
    renderServerMods();
  }
});

/* ---------- Правила (Codex) ---------- */

let rulesSections = null;
let rulesLoading = false;
let rulesCurrent = null;
let rulesCoverNow = 'cover';

const RULES_ROMAN = ['I', 'II', 'III', 'IV', 'V', 'VI', 'VII', 'VIII', 'IX', 'X'];
const RULES_NUM_RE = /^\s*(\d+(?:\.\d+)?)\.\s+/;
const RULES_ABC = 'абвгдежзиклмнопрст';

function pluralRu(n, one, few, many) {
  const m10 = n % 10;
  const m100 = n % 100;
  if (m10 === 1 && m100 !== 11) return `${n} ${one}`;
  if (m10 >= 2 && m10 <= 4 && (m100 < 12 || m100 > 14)) return `${n} ${few}`;
  return `${n} ${many}`;
}

function rulesCentred(node) {
  return node.nodeType === Node.ELEMENT_NODE && /text-align:\s*center/i.test(node.getAttribute('style') || '');
}

function rulesBlank(node) {
  return !node.textContent.replace(/\u00a0/g, ' ').trim() && !node.querySelector('img');
}

function rulesBlocks(pane) {
  const out = [];
  for (const n of pane.childNodes) {
    if (n.nodeType === Node.TEXT_NODE) {
      if (n.textContent.trim()) {
        const p = document.createElement('p');
        p.textContent = n.textContent.trim();
        out.push(p);
      }
      continue;
    }
    if (n.nodeType !== Node.ELEMENT_NODE) continue;
    if (n.tagName === 'DIV' && rulesCentred(n) && n.querySelector('p, div')) {
      for (const c of n.children) {
        c.setAttribute('style', 'text-align:center');
        out.push(c);
      }
      continue;
    }
    if (n.tagName === 'DIV') {
      let d = n;
      while (d.children.length === 1 && d.firstElementChild.tagName === 'DIV') d = d.firstElementChild;
      const p2 = document.createElement('p');
      copyArticleNodes(d, p2);
      out.push(p2);
      continue;
    }
    out.push(n);
  }
  return out;
}

function stripLeadingRuleNum(node) {
  const walker = document.createTreeWalker(node, NodeFilter.SHOW_TEXT, null);
  let t;
  while ((t = walker.nextNode())) {
    if (!t.nodeValue.trim()) continue;
    t.nodeValue = t.nodeValue.replace(RULES_NUM_RE, '');
    return;
  }
}

function parseRuleSection(pane, secIndex) {
  const list = rulesBlocks(pane);
  let title = '';
  let subtitle = '';
  let k = 0;
  while (k < list.length && (rulesBlank(list[k]) || list[k].tagName === 'HR')) k++;
  if (k < list.length && rulesCentred(list[k]) && !RULES_NUM_RE.test(list[k].textContent)) {
    title = list[k].textContent.trim();
    k++;
  }
  while (k < list.length && (rulesBlank(list[k]) || list[k].tagName === 'HR')) k++;
  if (k < list.length && rulesCentred(list[k]) && !RULES_NUM_RE.test(list[k].textContent)) {
    subtitle = list[k].textContent.trim();
    k++;
  }

  const items = [];
  const usedIds = new Set();
  let curRule = null;

  for (; k < list.length; k++) {
    const n = list[k];
    if (n.tagName === 'HR' || rulesBlank(n)) continue;
    const match = n.tagName === 'P' ? RULES_NUM_RE.exec(n.textContent) : null;
    if (match) {
      const code = `${secIndex}.${match[1]}`;
      let ruleId = `r${code.replace(/\./g, '-')}`;
      let dup = 2;
      while (usedIds.has(ruleId)) ruleId = `r${code.replace(/\./g, '-')}-${dup++}`;
      usedIds.add(ruleId);

      const cleanP = document.createElement('p');
      copyArticleNodes(n, cleanP);
      stripLeadingRuleNum(cleanP);

      curRule = {
        kind: 'rule',
        id: ruleId,
        code,
        isSub: match[1].includes('.'),
        nodes: [cleanP],
        lists: [],
      };
      items.push(curRule);
    } else if ((n.tagName === 'UL' || n.tagName === 'OL') && curRule) {
      const cleanList = document.createElement(n.tagName);
      copyArticleNodes(n, cleanList);
      curRule.lists.push(cleanList);
    } else {
      const noteNode = document.createElement('div');
      copyArticleNodes(n, noteNode);
      items.push({ kind: 'note', node: noteNode });
      curRule = null;
    }
  }

  const ruleCount = items.filter((it) => it.kind === 'rule').length;
  return { title, subtitle, items, ruleCount };
}

function parseRules(html) {
  const doc = new DOMParser().parseFromString(html, 'text/html');
  let secNum = 0;
  const sections = [...doc.querySelectorAll('.rules-menu-link')].map((link) => {
    const id = (link.getAttribute('href') || '').slice(1);
    const pane = doc.getElementById(id);
    if (!pane) return null;
    const iconEl = link.querySelector('i');
    const icon = iconEl ? iconEl.className : 'fa-scroll';
    const name = link.textContent.trim();
    const coverAttr = pane.getAttribute('data-cover') || 'cover';
    const cover = /^[a-z0-9-]+$/.test(coverAttr) ? coverAttr : 'cover';
    const isHome = id === 'home' || pane.classList.contains('rules-pane-home');
    if (isHome) {
      return { id, name, icon, cover, isHome: true, node: pane, ruleCount: 0, items: [] };
    }
    secNum++;
    const parsed = parseRuleSection(pane, secNum);
    return {
      id,
      name,
      icon,
      cover,
      isHome: false,
      secNum,
      roman: RULES_ROMAN[secNum - 1] || String(secNum),
      title: parsed.title || name,
      subtitle: parsed.subtitle,
      items: parsed.items,
      ruleCount: parsed.ruleCount,
    };
  }).filter(Boolean);
  return sections.length ? sections : null;
}

function setRulesHeroCover(cover) {
  const img = $('#rules-hero-bg');
  if (!img || cover === rulesCoverNow) return;
  rulesCoverNow = cover;
  img.classList.add('is-swapping');
  const nextUrl = `${SITE}/uploads/rules/${cover}-960.webp`;
  const pre = new Image();
  pre.onload = () => {
    if (rulesCoverNow !== cover) return;
    img.src = nextUrl;
    img.classList.remove('is-swapping');
  };
  pre.onerror = () => img.classList.remove('is-swapping');
  pre.src = nextUrl;
}

function normSearch(str) {
  return (str || '').toLowerCase().replace(/ё/g, 'е');
}

function highlightMatches(container, queryNorm) {
  if (!queryNorm) return;
  const walker = document.createTreeWalker(container, NodeFilter.SHOW_TEXT, null);
  const textNodes = [];
  let t;
  while ((t = walker.nextNode())) {
    if (normSearch(t.nodeValue).includes(queryNorm)) textNodes.push(t);
  }
  for (const node of textNodes) {
    const raw = node.nodeValue;
    const norm = normSearch(raw);
    const frag = document.createDocumentFragment();
    let pos = 0;
    let idx;
    while ((idx = norm.indexOf(queryNorm, pos)) !== -1) {
      if (idx > pos) frag.append(raw.slice(pos, idx));
      const mark = document.createElement('mark');
      mark.className = 'rules-hit';
      mark.textContent = raw.slice(idx, idx + queryNorm.length);
      frag.append(mark);
      pos = idx + queryNorm.length;
    }
    if (pos < raw.length) frag.append(raw.slice(pos));
    node.replaceWith(frag);
  }
}

function buildRuleRowElement(rule, queryNorm) {
  const row = document.createElement('div');
  row.className = `rules-item${rule.isSub ? ' is-sub' : ''}`;
  row.id = rule.id;

  const numBtn = document.createElement('button');
  numBtn.type = 'button';
  numBtn.className = 'rules-item-num';
  numBtn.dataset.ruleCopy = rule.id;
  numBtn.title = 'Скопировать ссылку на правило';
  numBtn.textContent = rule.code;

  const body = document.createElement('div');
  body.className = 'rules-item-body';
  for (const n of rule.nodes) body.append(n.cloneNode(true));

  for (const lst of rule.lists) {
    const cloned = lst.cloneNode(true);
    const lis = [...cloned.children].filter((c) => c.tagName === 'LI');
    const isShort = lis.length > 2 && lis.every((li) => li.textContent.trim().length <= 48);
    cloned.className = isShort ? 'rules-sublist is-short' : 'rules-sublist';
    lis.forEach((li, idx) => {
      const content = document.createElement('span');
      content.className = 'rules-sublist-text';
      while (li.firstChild) content.append(li.firstChild);
      const badge = document.createElement('span');
      badge.className = isShort ? 'rules-step-num' : 'rules-letter';
      badge.textContent = isShort ? String(idx + 1) : `${RULES_ABC[idx] || '–'})`;
      li.append(badge, content);
    });
    body.append(cloned);
  }

  if (queryNorm) highlightMatches(body, queryNorm);
  row.append(numBtn, body);
  return row;
}

function renderRulesSectionCard(section, queryNorm) {
  const frag = document.createDocumentFragment();
  const header = document.createElement('header');
  header.className = 'rules-sec-head';
  header.innerHTML = `
    <span class="rules-sec-diamond"><span class="rules-sec-roman">${escapeHtml(section.roman)}</span></span>
    <div class="rules-sec-title">
      <div class="rules-sec-kicker">Раздел ${section.secNum}</div>
      <h2>${escapeHtml(section.title)}</h2>
      ${section.subtitle ? `<p class="rules-sec-sub">${escapeHtml(section.subtitle)}</p>` : ''}
    </div>
    <span class="rules-sec-count">${escapeHtml(pluralRu(section.ruleCount, 'правило', 'правила', 'правил'))}</span>`;
  frag.append(header);

  const body = document.createElement('div');
  body.className = 'rules-sec-body';
  for (const it of section.items) {
    if (it.kind === 'rule') {
      if (queryNorm) {
        const text = `${it.code} ${it.nodes.map((n) => n.textContent).join(' ')} ${it.lists.map((l) => l.textContent).join(' ')}`;
        if (!normSearch(text).includes(queryNorm)) continue;
      }
      body.append(buildRuleRowElement(it, queryNorm));
    } else if (!queryNorm) {
      const note = document.createElement('div');
      note.className = 'rules-note';
      note.append(it.node.cloneNode(true));
      body.append(note);
    }
  }
  frag.append(body);
  return { frag, matchedCount: body.querySelectorAll('.rules-item').length };
}

function renderRules() {
  const list = $('#rules-list');
  const el = $('#rules-article');
  const meta = $('#rules-hero-meta');
  if (!rulesSections) {
    list.innerHTML = '';
    if (meta) meta.innerHTML = '';
    el.innerHTML = rulesLoading
      ? '<p class="news-empty">Загружаем правила…</p>'
      : `<p class="news-empty">Правила сейчас недоступны.</p><a class="btn btn-ghost article-site-link" href="${SITE}/rules">Читать на сайте</a>`;
    return;
  }

  const contentSections = rulesSections.filter((s) => !s.isHome);
  const totalRules = contentSections.reduce((sum, s) => sum + s.ruleCount, 0);
  if (meta) {
    meta.innerHTML = `
      <span>${wikiSvg('fa-layer-group')} ${pluralRu(contentSections.length, 'раздел', 'раздела', 'разделов')}</span>
      <span>${wikiSvg('fa-balance-scale')} ${pluralRu(totalRules, 'правило', 'правила', 'правил')}</span>`;
  }

  const rawQuery = ($('#rules-search')?.value || '').trim();
  const queryNorm = rawQuery.length >= 2 ? normSearch(rawQuery) : '';

  list.innerHTML = rulesSections.map((section) => `
    <li>
      <button class="rules-menu-btn" data-rules="${escapeHtml(section.id)}"${!queryNorm && section.id === rulesCurrent ? ' aria-current="true"' : ''}>
        <span class="wiki-cat-icon">${wikiSvg(section.icon)}</span>
        <span class="rules-menu-name">${escapeHtml(section.name)}</span>
        ${section.ruleCount > 0 ? `<span class="rules-menu-count">${section.ruleCount}</span>` : ''}
      </button>
    </li>`).join('');

  el.textContent = '';

  if (queryNorm) {
    setRulesHeroCover('cover');
    let totalFound = 0;
    const resultsWrap = document.createElement('div');
    resultsWrap.className = 'rules-search-results';

    for (const sec of contentSections) {
      const { frag, matchedCount } = renderRulesSectionCard(sec, queryNorm);
      if (matchedCount > 0) {
        totalFound += matchedCount;
        const block = document.createElement('section');
        block.className = 'rules-search-section';
        block.append(frag);
        resultsWrap.append(block);
      }
    }

    const head = document.createElement('div');
    head.className = 'rules-search-summary';
    head.textContent = totalFound > 0
      ? `Найдено ${pluralRu(totalFound, 'правило', 'правила', 'правил')} по запросу «${rawQuery}»`
      : `Ничего не найдено по запросу «${rawQuery}»`;
    el.append(head);
    if (totalFound > 0) el.append(resultsWrap);
    $('#rules-scroll').scrollTop = 0;
    return;
  }

  const idx = Math.max(0, rulesSections.findIndex((s) => s.id === rulesCurrent));
  const section = rulesSections[idx];
  setRulesHeroCover(section.cover || 'cover');

  if (section.isHome) {
    const homeWrap = document.createElement('div');
    homeWrap.className = 'rules-home-pane';
    homeWrap.innerHTML = `
      <div class="rules-home-intro">
        <div class="rules-home-diamond" aria-hidden="true">✦</div>
        <div class="rules-home-body" id="rules-home-body"></div>
      </div>`;
    el.append(homeWrap);
    copyArticleNodes(section.node, $('#rules-home-body'));

    if (contentSections.length) {
      const grid = document.createElement('div');
      grid.className = 'rules-chapter-grid';
      grid.innerHTML = contentSections.map((sec) => {
        const cover = sec.cover || 'cover';
        const imgUrl = `${SITE}/uploads/rules/${encodeURIComponent(cover)}-960.webp`;
        const firstRule = sec.items.find((it) => it.kind === 'rule');
        const preview = sec.subtitle || firstRule?.nodes?.[0]?.textContent?.trim() || '';
        return `
          <button type="button" class="rules-chapter-card" data-rules="${escapeHtml(sec.id)}">
            <span class="rules-chapter-media">
              <img class="rules-chapter-bg" src="${escapeHtml(imgUrl)}" alt="" loading="lazy" decoding="async">
            </span>
            <span class="rules-chapter-inner">
              <span class="rules-chapter-top">
                <span class="rules-chapter-roman">${escapeHtml(sec.roman)}</span>
                <span class="rules-chapter-count">${escapeHtml(pluralRu(sec.ruleCount, 'правило', 'правила', 'правил'))}</span>
              </span>
              <span class="rules-chapter-title">${wikiSvg(sec.icon)}<span>${escapeHtml(sec.title || sec.name)}</span></span>
              ${preview ? `<span class="rules-chapter-preview">${escapeHtml(preview)}</span>` : ''}
            </span>
          </button>`;
      }).join('');
      homeWrap.append(grid);
    }
  } else {
    const { frag } = renderRulesSectionCard(section, '');
    el.append(frag);

    const prev = idx > 0 ? rulesSections[idx - 1] : null;
    const next = idx < rulesSections.length - 1 ? rulesSections[idx + 1] : null;
    const nav = document.createElement('div');
    nav.className = 'rules-sec-nav';
    nav.innerHTML = `
      ${prev && !prev.isHome ? `<button type="button" class="btn btn-ghost" data-rules="${escapeHtml(prev.id)}">← ${escapeHtml(prev.name)}</button>` : '<span></span>'}
      ${next ? `<button type="button" class="btn btn-ghost" data-rules="${escapeHtml(next.id)}">${escapeHtml(next.name)} →</button>` : '<span></span>'}`;
    el.append(nav);
  }
  $('#rules-scroll').scrollTop = 0;
}

async function loadRules(forceRefresh = false) {
  if ((rulesSections && !forceRefresh) || rulesLoading) {
    if (document.body.dataset.page === 'rules') renderRules();
    return;
  }
  rulesLoading = true;
  const done = !rulesSections ? beginPageLoad('rules', 'Загрузка правил…') : () => {};
  if (!rulesSections && document.body.dataset.page === 'rules') renderRules();
  try {
    const parsed = parseRules(await invoke('fetch_rules'));
    if (parsed) {
      rulesSections = parsed;
      if (!rulesCurrent || !rulesSections.some((s) => s.id === rulesCurrent)) {
        rulesCurrent = rulesSections[0].id;
      }
    }
  } catch {
    // Следующая попытка будет при новом открытии вкладки.
  }
  rulesLoading = false;
  done();
  if (document.body.dataset.page === 'rules') renderRules();
}

$('#rules-search').addEventListener('input', renderRules);
$('#page-rules').addEventListener('click', (e) => {
  const copyBtn = e.target.closest('[data-rule-copy]');
  if (copyBtn) {
    const id = copyBtn.dataset.ruleCopy;
    const url = `${SITE}/rules#${id}`;
    for (const r of $('#rules-article').querySelectorAll('.rules-item.is-target')) r.classList.remove('is-target');
    copyBtn.closest('.rules-item')?.classList.add('is-target');
    navigator.clipboard?.writeText(url).then(
      () => toast('Ссылка на правило скопирована'),
      () => toast(url)
    );
    return;
  }
  const secBtn = e.target.closest('[data-rules]');
  if (secBtn) {
    if ($('#rules-search').value) $('#rules-search').value = '';
    rulesCurrent = secBtn.dataset.rules;
    renderRules();
    return;
  }
});

/* ---------- Карта ---------- */

let mapNoticeShown = false;

function dismissMapNotice() {
  const notice = $('#map-notice');
  if (notice) notice.hidden = true;
}

$('#map-notice-ok')?.addEventListener('click', dismissMapNotice);
$('#map-notice-close')?.addEventListener('click', dismissMapNotice);
$('#map-notice')?.addEventListener('click', (e) => {
  if (e.target === e.currentTarget) dismissMapNotice();
});
document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape' && !$('#map-notice')?.hidden) dismissMapNotice();
});

// Карта опрашивает сайт и держит видеопамять, во время игры это ни к чему.
function closeMapFrame() {
  const frame = $('#map-frame');
  frame.removeAttribute('src');
  frame.replaceWith(frame.cloneNode());
  if (document.body.dataset.page === 'map') showPage('home');
}

$('#open-map').addEventListener('click', async () => {
  const frame = $('#map-frame');
  showPage('map');
  if (!mapNoticeShown) {
    mapNoticeShown = true;
    const notice = $('#map-notice');
    if (notice) notice.hidden = false;
  }
  if (!frame.src) {
    const done = beginPageLoad('map', 'Загрузка карты…');
    let settled = false;
    const finish = () => {
      if (settled) return;
      settled = true;
      done();
    };
    const url = await invoke('map_embed_url').catch(() => null);
    if (!url) {
      finish();
      invoke('open_map').catch((error) => toast(error.message || String(error)));
      showPage('home');
      return;
    }
    frame.addEventListener('load', finish, { once: true });
    setTimeout(finish, 12000);
    frame.src = url;
  }
});

/* ---------- Обновление лаунчера ---------- */

let updateState = { phase: 'idle', version: null, downloaded: 0, total: 0, error: null };
let updateDismissedPhase = null; // '<phase>:<version>'

function formatMb(bytes) {
  return `${(bytes / (1024 * 1024)).toFixed(1)} МБ`;
}

function renderUpdateUI() {
  const st = updateState;
  const ver = st.version || '';
  const pct = st.total > 0 ? Math.min(100, Math.round((st.downloaded / st.total) * 100)) : 0;

  // 1) Кнопка-пилюля в шапке
  const btn = $('#update-btn');
  if (btn) {
    if (st.phase === 'downloading') {
      btn.hidden = false;
      btn.disabled = false;
      btn.classList.add('is-downloading');
      btn.textContent = st.total > 0 ? `↓ v${ver} · ${pct}%` : `↓ v${ver}…`;
      btn.title = 'Показать загрузку обновления';
    } else if (st.phase === 'ready') {
      btn.hidden = false;
      btn.disabled = false;
      btn.classList.remove('is-downloading');
      btn.textContent = `↻ Обновить до v${ver}`;
      btn.title = 'Установить обновление и перезапустить лаунчер';
    } else if (st.phase === 'installing') {
      btn.hidden = false;
      btn.disabled = true;
      btn.classList.remove('is-downloading');
      btn.textContent = 'Установка…';
    } else {
      btn.hidden = true;
    }
  }

  // 2) Ненавязчивая плашка в правом нижнем углу (не перебивает клики)
  const banner = $('#update-banner');
  if (banner) {
    const key = `${st.phase}:${ver}`;
    const dismissed = updateDismissedPhase === key;
    const busyGame = Boolean(app?.runningServer || modSync);
    const show = (st.phase === 'downloading' || st.phase === 'ready') && !dismissed && !busyGame;
    banner.hidden = !show;
    if (show) {
      const titleEl = $('#update-banner-title');
      const subEl = $('#update-banner-sub');
      const progEl = $('#update-banner-progress');
      const fillEl = $('#update-banner-fill');
      const metaEl = $('#update-banner-meta');
      const actionsEl = $('#update-banner-actions');
      if (st.phase === 'downloading') {
        titleEl.textContent = `Доступно обновление v${ver}`;
        subEl.textContent = 'Скачиваем в фоне — можно спокойно пользоваться лаунчером.';
        progEl.hidden = false;
        actionsEl.hidden = true;
        fillEl.style.width = st.total > 0 ? `${pct}%` : '22%';
        metaEl.textContent = st.total > 0
          ? `${pct}% · ${formatMb(st.downloaded)} из ${formatMb(st.total)}`
          : 'Подключаемся к серверу…';
      } else {
        titleEl.textContent = `Обновление v${ver} готово`;
        subEl.textContent = 'Установится за пару секунд, лаунчер перезапустится сам.';
        progEl.hidden = true;
        actionsEl.hidden = false;
      }
    }
  }

  // 3) Оверлей на время самой установки
  const overlay = $('#update-overlay');
  if (overlay) {
    overlay.hidden = st.phase !== 'installing';
    if (st.phase === 'installing') {
      $('#update-overlay-title').textContent = ver ? `Устанавливаем обновление v${ver}…` : 'Устанавливаем обновление…';
    }
  }

  // 4) Статус и кнопка в Настройках
  const hint = $('#settings-update-hint');
  const setBtn = $('#settings-update-btn');
  if (hint && setBtn) {
    if (st.phase === 'checking') {
      hint.textContent = 'Проверяем наличие новой версии…';
      setBtn.disabled = true;
      setBtn.textContent = 'Проверка…';
    } else if (st.phase === 'downloading') {
      hint.textContent = st.total > 0
        ? `Загружается v${ver} — ${pct}% (${formatMb(st.downloaded)} из ${formatMb(st.total)})`
        : `Загружается v${ver}…`;
      setBtn.disabled = true;
      setBtn.textContent = `${pct}%`;
    } else if (st.phase === 'ready') {
      hint.textContent = `Версия v${ver} скачана и готова к установке.`;
      setBtn.disabled = false;
      setBtn.textContent = `Обновить до v${ver}`;
    } else if (st.phase === 'installing') {
      hint.textContent = `Устанавливаем v${ver}…`;
      setBtn.disabled = true;
      setBtn.textContent = 'Установка…';
    } else if (st.phase === 'up_to_date') {
      hint.textContent = 'Установлена последняя версия лаунчера.';
      setBtn.disabled = false;
      setBtn.textContent = 'Проверить';
    } else if (st.phase === 'error') {
      hint.textContent = st.error || 'Не удалось проверить обновления.';
      setBtn.disabled = false;
      setBtn.textContent = 'Повторить';
    } else {
      hint.textContent = 'Проверяются автоматически при запуске.';
      setBtn.disabled = false;
      setBtn.textContent = 'Проверить';
    }
  }
}

async function installUpdate() {
  if (updateState.phase !== 'ready') return;
  try {
    await invoke('install_update');
  } catch (error) {
    toast(error.message || String(error));
  }
}

async function checkUpdate(manual = false) {
  try {
    const st = await invoke('check_update', { manual });
    if (st) {
      updateState = st;
      renderUpdateUI();
    }
    if (manual && st?.phase === 'up_to_date') {
      toast('У вас уже последняя версия лаунчера');
    } else if (manual && st?.phase === 'error' && st.error) {
      toast(st.error);
    }
  } catch (error) {
    if (manual) toast(error.message || String(error));
  }
}

listen('update-state', ({ payload }) => {
  if (!payload) return;
  const prevPhase = updateState.phase;
  updateState = payload;
  // Если баннер скрыли во время скачивания — один раз покажем его снова, когда загрузка дошла до 100%.
  if (prevPhase === 'downloading' && payload.phase === 'ready') {
    updateDismissedPhase = null;
  }
  renderUpdateUI();
});

$('#update-btn')?.addEventListener('click', () => {
  if (updateState.phase === 'ready') {
    installUpdate();
  } else if (updateState.phase === 'downloading') {
    updateDismissedPhase = null;
    renderUpdateUI();
  }
});
$('#update-banner-install')?.addEventListener('click', installUpdate);
$('#update-banner-later')?.addEventListener('click', () => {
  updateDismissedPhase = `${updateState.phase}:${updateState.version || ''}`;
  renderUpdateUI();
});
$('#update-banner-close')?.addEventListener('click', () => {
  updateDismissedPhase = `${updateState.phase}:${updateState.version || ''}`;
  renderUpdateUI();
});
$('#settings-update-btn')?.addEventListener('click', () => {
  if (updateState.phase === 'ready') installUpdate();
  else checkUpdate(true);
});

async function hydrateSiteCache() {
  try {
    const cache = await invoke('get_cached_site_data');
    if (Array.isArray(cache.news) && cache.news.length && !news) {
      news = cache.news;
      renderHomeNews();
      renderNewsFilters();
      renderNewsList();
    }
    if (cache.wikiIndex?.categories && !wikiCategories) {
      wikiCategories = cache.wikiIndex.categories;
    }
    if (cache.rulesHtml && !rulesSections) {
      rulesSections = parseRules(cache.rulesHtml);
      rulesCurrent = rulesSections && rulesSections[0].id;
    }
    if (cache.modsHtml && !serverModsCatalog) {
      serverModsCatalog = parseServerModsHtml(cache.modsHtml, false);
      const badge = $('#mods-tab-server-count');
      if (badge && serverModsCatalog) badge.textContent = String(serverModsCatalog.total);
      updateModsHeroMeta();
    }
  } catch {}
}

function prewarmSiteData() {
  // Тихое фоновое обновление кэша через общий keep-alive пул, чтобы все вкладки открывались за 0 мс.
  loadWiki(true);
  loadRules(true);
  loadServerModsCatalog(true);
}

/* ---------- История обновлений и модалка «Что нового» ---------- */

let changelogData = null;
let whatsNewPendingAck = false;

const CHANGELOG_TAGS = {
  new: { label: 'Новое', cls: 'is-new' },
  improved: { label: 'Улучшено', cls: 'is-improved' },
  fixed: { label: 'Исправлено', cls: 'is-fixed' },
};

const changelogDateFmt = new Intl.DateTimeFormat('ru-RU', { day: 'numeric', month: 'long', year: 'numeric' });
function formatChangelogDate(iso) {
  if (!iso) return '';
  const d = new Date(`${iso}T12:00:00`);
  return Number.isNaN(d.getTime()) ? iso : changelogDateFmt.format(d);
}

function renderChangelogHighlights(highlights, inModal = false) {
  if (!highlights || !highlights.length) return '';
  return `<div class="changelog-bento">${highlights.map((h) => {
    const tag = h.target ? 'button' : 'div';
    const attrs = h.target
      ? `type="button" class="changelog-feature is-link" data-changelog-go="${escapeHtml(h.target)}"${inModal ? ' data-changelog-modal="1"' : ''}`
      : 'class="changelog-feature"';
    return `
      <${tag} ${attrs}>
        ${h.image ? `<span class="changelog-feature-media"><img src="${escapeHtml(h.image)}" alt="" loading="lazy" decoding="async"></span>` : ''}
        <span class="changelog-feature-inner">
          <span class="changelog-feature-title">${escapeHtml(h.title)}</span>
          <span class="changelog-feature-text">${escapeHtml(h.text)}</span>
          ${h.cta ? `<span class="changelog-feature-cta">${escapeHtml(h.cta)} →</span>` : ''}
        </span>
      </${tag}>`;
  }).join('')}</div>`;
}

function renderChangelogItems(items, compact = false) {
  if (!items || !items.length) return '';
  return `<ul class="changelog-items${compact ? ' is-compact' : ''}">${items.map((it) => {
    const meta = CHANGELOG_TAGS[it.tag] || { label: it.tag, cls: '' };
    return `<li><span class="changelog-dot ${meta.cls}" title="${escapeHtml(meta.label)}" aria-hidden="true"></span><span class="changelog-text">${escapeHtml(it.text)}</span></li>`;
  }).join('')}</ul>`;
}

function renderChangelogPage() {
  const list = $('#changelog-list');
  const pill = $('#changelog-current-pill');
  if (!list || !changelogData) return;
  if (pill) pill.textContent = `Установлена v${changelogData.currentVersion}`;

  list.innerHTML = changelogData.entries.map((entry, idx) => {
    const isCurrent = entry.version === changelogData.currentVersion;
    const isUpcoming = idx === 0 && !isCurrent;
    const hasCover = Boolean(entry.cover);
    return `
      <article class="changelog-card${isCurrent || isUpcoming ? ' is-latest' : ''}${hasCover ? ' has-cover' : ''}">
        ${hasCover ? `
          <div class="changelog-card-banner">
            <img src="${escapeHtml(entry.cover)}" alt="" loading="lazy" decoding="async">
            <div class="changelog-card-banner-inner">
              <div class="changelog-card-ver">
                <span class="changelog-ver-pill">v${escapeHtml(entry.version)}</span>
                ${isCurrent ? '<span class="changelog-state-pill">Текущая</span>' : ''}
                ${isUpcoming ? '<span class="changelog-state-pill is-next">Следующий релиз</span>' : ''}
                <span class="changelog-date">${escapeHtml(formatChangelogDate(entry.date))}</span>
              </div>
              <h2 class="changelog-card-title">${escapeHtml(entry.title)}</h2>
              ${entry.subtitle ? `<p class="changelog-card-sub">${escapeHtml(entry.subtitle)}</p>` : ''}
            </div>
          </div>` : `
          <header class="changelog-card-head">
            <div class="changelog-card-ver">
              <span class="changelog-ver-pill">v${escapeHtml(entry.version)}</span>
              ${isCurrent ? '<span class="changelog-state-pill">Текущая</span>' : ''}
            </div>
            <span class="changelog-date">${escapeHtml(formatChangelogDate(entry.date))}</span>
          </header>
          <h2 class="changelog-card-title">${escapeHtml(entry.title)}</h2>`}
        <div class="changelog-card-body">
          ${renderChangelogHighlights(entry.highlights, false)}
          ${entry.highlights?.length && entry.items?.length ? '<div class="changelog-more-label">Также в обновлении</div>' : ''}
          ${renderChangelogItems(entry.items, Boolean(entry.highlights?.length))}
        </div>
      </article>`;
  }).join('');
}

function cmpSemver(a, b) {
  const pa = String(a || '').split('.').map((n) => parseInt(n, 10) || 0);
  const pb = String(b || '').split('.').map((n) => parseInt(n, 10) || 0);
  for (let i = 0; i < 3; i++) {
    if ((pa[i] || 0) !== (pb[i] || 0)) return (pa[i] || 0) - (pb[i] || 0);
  }
  return 0;
}

function collectWhatsNewEntries(data) {
  if (!data || !data.entries.length) return [];
  const from = data.updatedFrom;
  if (!from) return [data.entries[0]];
  return data.entries.filter((e) => cmpSemver(e.version, from) > 0);
}

function openWhatsNewModal(entries, { ackOnClose = false } = {}) {
  const modal = $('#whats-new-modal');
  if (!modal || !entries.length) return;
  whatsNewPendingAck = ackOnClose;
  const top = entries[0];
  const heroBg = $('#whats-new-hero-bg');
  const cover = top.cover || 'https://alegacy.online/uploads/cosmetics/covers/pets-960.webp';
  if (heroBg) heroBg.src = cover;

  $('#whats-new-badge').textContent = `Обновление ${top.version}`;
  $('#whats-new-date').textContent = formatChangelogDate(top.date);
  $('#whats-new-title').textContent = top.title;
  const sub = $('#whats-new-sub');
  const subText = entries.length > 1
    ? `Собрали всё важное из ${entries.length} последних версий.`
    : (top.subtitle || '');
  sub.textContent = subText;
  sub.hidden = !subText;

  const multi = entries.length > 1;
  $('#whats-new-content').innerHTML = entries.map((entry, idx) => `
    <div class="whats-new-release">
      ${multi && idx > 0 ? `<div class="whats-new-release-head"><span class="changelog-ver-pill">v${escapeHtml(entry.version)}</span><span>${escapeHtml(entry.title)}</span></div>` : ''}
      ${renderChangelogHighlights(entry.highlights, true)}
      ${entry.highlights?.length && entry.items?.length ? '<div class="changelog-more-label">Также в обновлении</div>' : ''}
      ${renderChangelogItems(entry.items, true)}
    </div>`).join('');

  modal.showModal();
  modal.querySelector('.whats-new-body')?.focus();
}

function acknowledgeWhatsNew() {
  if (!whatsNewPendingAck) return;
  whatsNewPendingAck = false;
  if (changelogData) changelogData.updatedFrom = null;
  invoke('mark_changelog_seen').catch(() => {});
}

document.addEventListener('click', (e) => {
  const go = e.target.closest('[data-changelog-go]');
  if (!go) return;
  if (go.dataset.changelogModal) $('#whats-new-modal')?.close();
  showPage(go.dataset.changelogGo);
});

$('#whats-new-modal')?.addEventListener('close', acknowledgeWhatsNew);
$('#whats-new-ok')?.addEventListener('click', () => $('#whats-new-modal').close());
$('#whats-new-close')?.addEventListener('click', () => $('#whats-new-modal').close());
$('#whats-new-history')?.addEventListener('click', () => {
  $('#whats-new-modal').close();
  showPage('changelog');
});
$('#whats-new-modal')?.addEventListener('click', (e) => {
  if (e.target === e.currentTarget) e.currentTarget.close();
});
$('#changelog-preview-btn')?.addEventListener('click', () => {
  if (!changelogData?.entries?.length) return;
  openWhatsNewModal([changelogData.entries[0]], { ackOnClose: false });
});

async function loadChangelog() {
  try {
    changelogData = await invoke('get_changelog');
    if (document.body.dataset.page === 'changelog') renderChangelogPage();
    if (changelogData.updatedFrom !== null && changelogData.entries.length) {
      const visible = collectWhatsNewEntries(changelogData).filter((e) => !e.silent);
      if (!visible.length) {
        changelogData.updatedFrom = null;
        invoke('mark_changelog_seen').catch(() => {});
      } else {
        setTimeout(() => {
          if ($('#confirm-modal')?.open || $('#mod-detail-modal')?.open) return;
          openWhatsNewModal(visible, { ackOnClose: true });
        }, 380);
      }
    }
  } catch {}
}

/* ---------- Старт ---------- */

window.__TAURI__.app.getVersion().then((version) => {
  $('#brand-version').textContent = `v ${version}`;
});
spawnEmbers();
loadChangelog();
hydrateSiteCache().finally(() => {
  refreshNews();
  setTimeout(prewarmSiteData, 900);
});
setInterval(refreshNews, 10 * 60 * 1000);
renderHomeNews();
renderNewsFilters();
renderNewsList();
invoke('get_state').then((view) => {
  apply(view);
  refreshOptimumStatus(false);
  refreshPing();
  setInterval(refreshPing, 30000);
  refreshStatus();
  setInterval(refreshStatus, 5 * 60 * 1000);
  checkUpdate();
  setInterval(checkUpdate, 4 * 60 * 60 * 1000);
});
