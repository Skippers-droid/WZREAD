(function () {
  var canvas = document.getElementById('petals');
  if (!canvas) return;
  var ctx = canvas.getContext('2d');
  if (!ctx) return;

  var petals = [];
  var count = 28;

  function resize() {
    canvas.width = window.innerWidth;
    canvas.height = window.innerHeight;
  }

  function makePetal() {
    return {
      x: Math.random() * canvas.width,
      y: Math.random() * canvas.height,
      r: 3 + Math.random() * 5,
      vy: 0.4 + Math.random() * 0.9,
      vx: -0.5 + Math.random(),
      a: Math.random() * Math.PI * 2,
    };
  }

  function step() {
    ctx.clearRect(0, 0, canvas.width, canvas.height);
    for (var i = 0; i < petals.length; i++) {
      var p = petals[i];
      p.y += p.vy;
      p.x += p.vx;
      p.a += 0.02;
      if (p.y > canvas.height + 20) {
        p.y = -20;
        p.x = Math.random() * canvas.width;
      }
      if (p.x < -20) p.x = canvas.width + 20;
      if (p.x > canvas.width + 20) p.x = -20;
      ctx.save();
      ctx.translate(p.x, p.y);
      ctx.rotate(p.a);
      ctx.fillStyle = 'rgba(255, 122, 168, 0.55)';
      ctx.beginPath();
      ctx.ellipse(0, 0, p.r, p.r * 0.6, 0, 0, Math.PI * 2);
      ctx.fill();
      ctx.restore();
    }
    requestAnimationFrame(step);
  }

  resize();
  window.addEventListener('resize', function () {
    resize();
    petals = [];
    for (var i = 0; i < count; i++) petals.push(makePetal());
  });
  for (var i = 0; i < count; i++) petals.push(makePetal());
  step();
})();