(function () {
  try {
    var choice = localStorage.getItem('swoopd-theme');
    var dark =
      choice === 'dark' ||
      ((!choice || choice === 'system') &&
        window.matchMedia('(prefers-color-scheme: dark)').matches);
    document.documentElement.dataset.theme = dark ? 'dark' : 'light';
  } catch (error) {
    document.documentElement.dataset.theme = 'dark';
  }
})();
