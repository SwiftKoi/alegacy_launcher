'use strict';

// Одна праздничная версия. Единая дата для всех игроков по московскому времени.
(() => {
  const end = Date.parse('2027-01-20T00:00:00+03:00');
  let timer;

  function refresh() {
    clearTimeout(timer);
    const remaining = end - Date.now();
    document.documentElement.classList.toggle('new-year', remaining > 0);
    if (remaining > 0) {
      // Короткий таймер учитывает перевод часов и не превышает лимит setTimeout.
      timer = setTimeout(refresh, Math.min(remaining, 60_000));
    }
  }

  refresh();
  document.addEventListener('visibilitychange', refresh);
  window.addEventListener('focus', refresh);
})();
