// Hint mode: a label on each link and control in the view. Type a label to
// click its element. Shift on the last letter opens a link in a new buffer.
// The mode stays on after a click, until the hint key or Esc.
//
// This script runs in the client content world (see Buffer::sethints), so
// the page cannot see it or change it, and it runs with page JavaScript
// off. It shares the DOM with the page.
(function () {
  if (window.__surfHints) return;

  var SEL = [
    'a[href]', 'area[href]', 'button', 'input:not([type=hidden])', 'select',
    'textarea', 'summary', 'label[for]', '[onclick]', '[contenteditable=""]',
    '[contenteditable=true]', '[tabindex]:not([tabindex="-1"])',
    '[role=button]', '[role=link]', '[role=tab]', '[role=checkbox]',
    '[role=radio]', '[role=menuitem]', '[role=option]', '[role=switch]',
    '[role=treeitem]',
  ].join(',');
  var TEXTTYPES = /^(text|search|email|url|tel|password|number|date|datetime-local|month|time|week)$/;

  var chars = 'sadfjklewcmpgh';
  var on = false;
  var typed = '';
  var hints = []; // {el, label, node}
  var host = null;
  var timer = 0;

  function post(msg) {
    var h = window.webkit && window.webkit.messageHandlers.surfhints;
    if (h) h.postMessage(msg);
  }

  function editable(el) {
    if (el.isContentEditable || el.tagName === 'TEXTAREA' || el.tagName === 'SELECT')
      return true;
    return el.tagName === 'INPUT' && TEXTTYPES.test(el.type || 'text');
  }

  // The first rectangle of el in the view that is not under another element.
  function place(el) {
    if (el.disabled) return null;
    var st = getComputedStyle(el);
    if (st.visibility === 'hidden' || st.display === 'none') return null;
    var rs = el.getClientRects();
    for (var i = 0; i < rs.length; i++) {
      var r = rs[i];
      if (r.width < 3 || r.height < 3) continue;
      if (r.bottom <= 0 || r.right <= 0 || r.top >= innerHeight || r.left >= innerWidth)
        continue;
      var x = Math.min(Math.max(r.left + r.width / 2, 0), innerWidth - 1);
      var y = Math.min(Math.max(r.top + r.height / 2, 0), innerHeight - 1);
      var hit = document.elementFromPoint(x, y);
      if (hit && (hit === el || el.contains(hit) || hit.contains(el) ||
                  (el.labels && [].indexOf.call(el.labels, hit) >= 0)))
        return r;
    }
    return null;
  }

  // n labels of the same length, so that no label is a prefix of another.
  function labels(n) {
    var len = 1;
    while (Math.pow(chars.length, len) < n) len++;
    var out = [];
    for (var i = 0; i < n; i++) {
      var s = '', k = i;
      for (var j = 0; j < len; j++) {
        s = chars[k % chars.length] + s;
        k = Math.floor(k / chars.length);
      }
      out.push(s);
    }
    return out;
  }

  function clear() {
    if (host) host.remove();
    host = null;
    hints = [];
    typed = '';
  }

  function render() {
    clear();
    if (!on || !document.documentElement) return;

    var found = [];
    var els = document.querySelectorAll(SEL);
    for (var i = 0; i < els.length; i++) {
      var el = els[i];
      // A control inside a link or a button: the outer element gets the label.
      var outer = el.parentElement && el.parentElement.closest('a[href],button');
      if (outer && found.some(function (f) { return f.el === outer; })) continue;
      var r = place(el);
      if (r) found.push({ el: el, r: r });
    }

    host = document.createElement('surf-hints');
    host.style.cssText = 'all:initial;position:fixed;inset:0;pointer-events:none;' +
      'z-index:2147483647;';
    var root = host.attachShadow({ mode: 'closed' });
    var css = document.createElement('style');
    css.textContent =
      'b{position:fixed;font:bold 11px/1 Menlo,monospace;text-transform:uppercase;' +
      'padding:2px 3px;background:#fff27a;color:#3b2a1c;border:1px solid #c98a4f;' +
      'box-shadow:1px 1px 0 #3b2a1c;white-space:nowrap}' +
      'b i{font-style:normal;opacity:.35}';
    root.appendChild(css);

    var ls = labels(found.length);
    found.forEach(function (f, i) {
      var node = document.createElement('b');
      node.style.left = Math.max(f.r.left, 0) + 'px';
      node.style.top = Math.max(f.r.top, 0) + 'px';
      root.appendChild(node);
      hints.push({ el: f.el, label: ls[i], node: node });
    });
    update();
    (document.body || document.documentElement).appendChild(host);
  }

  function update() {
    hints.forEach(function (h) {
      var match = h.label.indexOf(typed) === 0;
      h.node.style.display = match ? '' : 'none';
      if (match) {
        h.node.innerHTML = '';
        var t = document.createElement('i');
        t.textContent = typed;
        h.node.appendChild(t);
        h.node.appendChild(document.createTextNode(h.label.slice(typed.length)));
      }
    });
  }

  function later(ms) {
    clearTimeout(timer);
    timer = setTimeout(render, ms);
  }

  function activate(el, newbuffer) {
    var a = el.closest('a[href]');
    if (a && (newbuffer || a.target === '_blank')) {
      post('open:' + a.href);
      later(0);
      return;
    }
    if (editable(el)) {
      // Leave the mode, so that the keys type into the field.
      el.focus();
      set(false);
      post('off');
      return;
    }
    var r = el.getBoundingClientRect();
    var o = { bubbles: true, cancelable: true, view: window,
              clientX: r.left + r.width / 2, clientY: r.top + r.height / 2 };
    ['pointerover', 'mouseover', 'pointerdown', 'mousedown', 'pointerup', 'mouseup']
      .forEach(function (t) {
        var E = t.indexOf('pointer') === 0 && window.PointerEvent ? PointerEvent : MouseEvent;
        el.dispatchEvent(new E(t, o));
      });
    if (el.focus) el.focus({ preventScroll: true });
    el.click();
    // The page can change after a click. A new page load shows the labels
    // again from Buffer::did_finish.
    later(250);
  }

  function onkey(e) {
    if (!on || e.metaKey || e.ctrlKey || e.altKey) return;
    var k = e.key;
    if (k === 'Escape') {
      set(false);
      post('off');
    } else if (k === 'Backspace') {
      typed = typed.slice(0, -1);
      update();
    } else if (k.length === 1 && k !== ' ') {
      var c = k.toLowerCase();
      var next = typed + c;
      var m = hints.filter(function (h) { return h.label.indexOf(next) === 0; });
      if (m.length === 1 && m[0].label === next) {
        typed = '';
        activate(m[0].el, e.shiftKey);
      } else if (m.length) {
        typed = next;
        update();
      }
    } else {
      // Space, arrows and page keys scroll the page as usual.
      return;
    }
    e.preventDefault();
    e.stopImmediatePropagation();
  }

  function onmove() {
    if (on) later(100);
  }

  function set(v, cs) {
    if (cs) chars = cs;
    if (v === on) {
      if (v) render();
      return;
    }
    on = v;
    if (on) {
      window.addEventListener('keydown', onkey, true);
      window.addEventListener('scroll', onmove, true);
      window.addEventListener('resize', onmove, true);
      var f = document.activeElement;
      if (f && f !== document.body && editable(f)) f.blur();
      render();
    } else {
      window.removeEventListener('keydown', onkey, true);
      window.removeEventListener('scroll', onmove, true);
      window.removeEventListener('resize', onmove, true);
      clearTimeout(timer);
      clear();
    }
  }

  window.__surfHints = { set: set };
})();
