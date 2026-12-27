window.renderStartupError = function () {
  var el = document.getElementById('detail');
  if (el && window.__WZREAD_STARTUP_ERROR__) {
    el.textContent = window.__WZREAD_STARTUP_ERROR__;
  }
};

window.renderStartupError();
