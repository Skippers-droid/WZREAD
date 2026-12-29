(function () {
  var nextId = 1;
  var pending = {};

  function call(method, params) {
    return new Promise(function (resolve) {
      var id = nextId++;
      pending[id] = resolve;
      window.parent.postMessage({ wzreadTheme: true, id: id, method: method, params: params || {} }, '*');
    });
  }

  window.addEventListener('message', function (event) {
    var data = event.data;
    if (!data || data.wzreadTheme !== true || !(data.id in pending)) return;
    var resolve = pending[data.id];
    delete pending[data.id];
    resolve(data);
  });

  call('library.read', {}).then(function (res) {
    if (res && res.result) {
      var el = document.getElementById('count');
      if (el) el.textContent = String(res.result.comics || 0);
    }
  });

  var button = document.getElementById('open');
  if (button) {
    button.addEventListener('click', function () {
      call('navigation.open', { path: '/settings' });
    });
  }
})();