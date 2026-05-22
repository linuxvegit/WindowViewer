// Panel main script. Phase 1: list render + sticky Z-order + click activate.
// Phase 2 will add: icon lazy loading, listening to windows-changed events.
// See spec §6.3.

import {
  listWindows,
  activate,
  onWorkerRestarted,
  onWorkerFatal,
} from './ipc.js';

const listEl = document.getElementById('window-list');
const statusEl = document.getElementById('status');
const bannerEl = document.getElementById('banner');

// Sticky position list.
let displayedHwnds = [];
let infoByHwnd = new Map();

async function refresh({ resetOrder = false } = {}) {
  let wins;
  try {
    wins = await listWindows();
  } catch (e) {
    const msg = `listWindows failed: ${String(e)}`;
    statusEl.textContent = msg;
    bannerEl.textContent = msg;
    bannerEl.classList.add('visible');
    console.error(msg, e);
    return;
  }

  const incomingHwnds = wins.map((w) => w.hwnd);
  const incomingSet = new Set(incomingHwnds);
  infoByHwnd = new Map(wins.map((w) => [w.hwnd, w]));

  if (resetOrder || displayedHwnds.length === 0) {
    // Initial fill or F5 reset → adopt backend Z-order verbatim.
    displayedHwnds = incomingHwnds.slice();
  } else {
    // Diff:
    //   - keep order of existing HWNDs still present
    //   - drop HWNDs no longer present
    //   - PREPEND new HWNDs to the top (most recent first; EnumWindows
    //     returns them in Z-order, so the topmost new window leads)
    const kept = displayedHwnds.filter((h) => incomingSet.has(h));
    const existingSet = new Set(kept);
    const prepended = incomingHwnds.filter((h) => !existingSet.has(h));
    displayedHwnds = [...prepended, ...kept];
  }

  render();
}

function render() {
  listEl.innerHTML = '';
  for (const hwnd of displayedHwnds) {
    const info = infoByHwnd.get(hwnd);
    if (!info) continue;
    const item = document.createElement('li');
    item.className = 'window-item';
    if (info.is_minimized) item.classList.add('is-minimized');
    if (info.is_maximized) item.classList.add('is-maximized');
    item.dataset.hwnd = String(hwnd);

    const title = document.createElement('div');
    title.className = 'title';
    title.textContent = info.title;
    item.appendChild(title);

    const sub = document.createElement('div');
    sub.className = 'sub';
    sub.textContent = info.process_name;
    item.appendChild(sub);

    item.addEventListener('click', async () => {
      try {
        const result = await activate(hwnd);
        if (result === 'deferred') {
          pulse(item);
        }
      } catch (e) {
        if (String(e).includes('window gone')) {
          displayedHwnds = displayedHwnds.filter((h) => h !== hwnd);
          infoByHwnd.delete(hwnd);
          render();
        }
      }
    });

    listEl.appendChild(item);
  }
  statusEl.textContent = `${displayedHwnds.length} windows`;
}

function pulse(el) {
  el.classList.add('pulse');
  setTimeout(() => el.classList.remove('pulse'), 500);
}

function showBanner(text, durationMs = 5000) {
  bannerEl.textContent = text;
  bannerEl.classList.add('visible');
  setTimeout(() => bannerEl.classList.remove('visible'), durationMs);
}

// F5 → reset order.
window.addEventListener('keydown', (e) => {
  if (e.key === 'F5') {
    e.preventDefault();
    refresh({ resetOrder: true });
  }
});

// Worker events.
(async () => {
  await onWorkerRestarted(() => showBanner('窗口监听已恢复', 5000));
  await onWorkerFatal(() =>
    showBanner('WindowViewer 内部出错,请重启', 30000),
  );
})();

// Initial fill.
refresh();
// Phase 2 replaces this poll with windows-changed event subscription.
setInterval(() => refresh(), 2000);
