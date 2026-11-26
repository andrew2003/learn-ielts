(function () {
  try {
    var saved = JSON.parse(window.localStorage.getItem("learn-ielts.prefs.v1"));
    var root = document.documentElement;
    if (saved && (saved.theme === "light" || saved.theme === "dark")) {
      root.setAttribute("data-theme", saved.theme);
    }
    if (saved && (saved.language === "vi" || saved.language === "en")) {
      root.lang = saved.language;
    }
  } catch (error) {
    // Nothing to apply; the app starts with its own defaults.
  }
})();
