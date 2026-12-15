'use strict';

// Одна праздничная версия. Единая дата для всех игроков по московскому времени.
(() => {
  const end = window.__ALEGACY_NEW_YEAR_END_MS__ ?? 0;
  let timer;
  let iconWinter;

  function refresh() {
    clearTimeout(timer);
    const remaining = end - Date.now();
    const winter = remaining > 0;
    document.documentElement.classList.toggle('new-year', winter);
    if (iconWinter !== winter && window.__TAURI__?.core) {
      iconWinter = winter;
      window.__TAURI__.core.invoke('set_seasonal_icon', { winter }).catch(error => {
        iconWinter = undefined;
        console.warn('Не удалось сменить значок окна', error);
      });
    }
    if (winter) {
      // Короткий таймер учитывает перевод часов и не превышает лимит setTimeout.
      timer = setTimeout(refresh, Math.min(remaining, 60_000));
    }
  }

  refresh();
  document.addEventListener('visibilitychange', refresh);
  window.addEventListener('focus', refresh);
})();
