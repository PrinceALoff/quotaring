// QuotaRing - tray window UI. No framework: plain DOM, talks to the Rust side with invoke().
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const PALETTE = ['#e8825c', '#34c4b0', '#9e7af2', '#f078aa', '#68a0fa', '#f6c344'];
const $ = (id) => document.getElementById(id);
const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));

let cfg = { live_limits: false, refresh_secs: 120, accounts: [] };
let states = [];
let lastUpdate = null;
let busy = false;
let timer = null;
const alerted = {};

// ---------- formatting ----------
const fmtTokens = (n) => (n >= 1e6 ? (n / 1e6).toFixed(1).replace('.', ',') + ' M' : n >= 1e3 ? Math.round(n / 1e3) + ' k' : String(n));
function fmtReset(ts) {
  const s = ts - Date.now() / 1000;
  if (s < 60) return 'moins d’une minute';
  const m = Math.floor(s / 60), h = Math.floor(m / 60), d = Math.floor(h / 24);
  if (d >= 1) return `${d} j ${h % 24} h`;
  return `${h} h ${String(m % 60).padStart(2, '0')}`;
}
const level = (p) => (p >= 95 ? 'crit' : p >= 80 ? 'warn' : 'ok');
const levelColor = (p) => (p >= 95 ? '#f05454' : p >= 80 ? '#f6a634' : '#3ec87a');
function darker(hex, k = 0.72) {
  const n = parseInt(hex.slice(1), 16);
  const c = [(n >> 16) & 255, (n >> 8) & 255, n & 255].map((v) => Math.round(v * k));
  return `rgb(${c.join(',')})`;
}
function initial(name) {
  const w = String(name).split('(')[0].trim().split(/\s+/);
  return (w[w.length - 1] || '?')[0].toUpperCase();
}
function ageText(min) {
  return min >= 120 ? `${Math.floor(min / 60)} h` : `${min} min`;
}

// ---------- cards ----------
function cardHtml(s) {
  let h = `<div class="card" data-id="${esc(s.id)}">
    <div class="top">
      <div class="avatar" style="background:linear-gradient(135deg,${esc(s.color)},${darker(s.color)})">${esc(initial(s.name))}</div>
      <div class="who"><div class="name" data-edit="${esc(s.id)}">${esc(s.name)}</div><div class="sub">${esc(s.sub)}</div></div>
    </div>`;
  if (s.status) h += `<div class="status${s.info ? ' info' : ''}">${esc(s.status)}</div>`;
  else if (s.stale_min) h += `<div class="status info">Dernier relevé il y a ${ageText(s.stale_min)}. Il se met à jour quand tu utilises l’outil, rien à reconnecter.</div>`;
  for (const b of s.buckets) {
    const p = b.pct;
    h += `<div class="bar"><div class="bl"><span>${esc(b.label)}${b.resets_at && b.resets_at * 1000 > Date.now() ? ` <em>· remise à zéro dans ${fmtReset(b.resets_at)}</em>` : ''}</span><b>${p == null ? '—' : Math.round(p) + ' %'}</b></div>
      <div class="track"><div class="fill lvl-${level(p ?? 0)}" data-w="${p == null ? 0 : Math.max(p, p > 0 ? 1.5 : 0)}"></div></div></div>`;
  }
  if (s.tokens) h += `<div class="chips"><span><i>5 h</i>${fmtTokens(s.tokens.h5)}</span><span><i>jour</i>${fmtTokens(s.tokens.day)}</span><span><i>7 j</i>${fmtTokens(s.tokens.d7)}</span></div>`;
  return h + '</div>';
}

function render() {
  const el = $('cards');
  el.innerHTML = states.length
    ? states.map(cardHtml).join('')
    : '<div class="card empty">Aucun compte pour l’instant.<br>Ajoute ton premier compte ci-dessous.</div>';
  $('maj').textContent = lastUpdate ? `Mis à jour à ${lastUpdate.toLocaleTimeString('fr-FR', { hour: '2-digit', minute: '2-digit' })}  ·  automatique` : 'Relevé en cours…';
  animateBars();
  el.querySelectorAll('[data-edit]').forEach((n) => (n.ondblclick = () => openEdit(n.dataset.edit)));
}

function animateBars() {
  requestAnimationFrame(() => requestAnimationFrame(() => document.querySelectorAll('.fill').forEach((f) => (f.style.width = f.dataset.w + '%'))));
}
function replayBars() {
  document.querySelectorAll('.fill').forEach((f) => { f.style.transition = 'none'; f.style.width = '0%'; });
  requestAnimationFrame(() => requestAnimationFrame(() => document.querySelectorAll('.fill').forEach((f) => { f.style.transition = ''; f.style.width = f.dataset.w + '%'; })));
}

// ---------- tray icon (ring + number, drawn here and sent to Rust) ----------
function worst() {
  let w = -1;
  for (const s of states) for (const b of s.buckets) if (b.pct != null) w = Math.max(w, b.pct);
  return w;
}
function drawTray() {
  const S = 64, c = document.createElement('canvas');
  c.width = c.height = S;
  const g = c.getContext('2d');
  const p = worst();
  g.fillStyle = '#16161e';
  g.beginPath(); g.arc(32, 32, 32, 0, 7); g.fill();
  g.lineWidth = 8; g.lineCap = 'round';
  g.strokeStyle = '#4a4a5c';
  g.beginPath(); g.arc(32, 32, 24, 0, 7); g.stroke();
  if (p >= 0) {
    g.strokeStyle = levelColor(p);
    g.beginPath(); g.arc(32, 32, 24, -Math.PI / 2, -Math.PI / 2 + Math.PI * 2 * Math.max(0.04, Math.min(100, p) / 100)); g.stroke();
  }
  const t = p < 0 ? 'IA' : String(Math.round(p));
  g.fillStyle = '#fff'; g.textAlign = 'center'; g.textBaseline = 'middle';
  g.font = `700 ${t.length > 2 ? 22 : 28}px "Segoe UI", system-ui, sans-serif`;
  g.fillText(t, 32, 34);
  const tip = ['QuotaRing', ...states.map((s) => { const m = Math.max(-1, ...s.buckets.map((b) => b.pct ?? -1)); return `${s.name} : ${m >= 0 ? Math.round(m) + ' %' : s.tokens ? fmtTokens(s.tokens.h5) + ' tokens/5 h' : '—'}`; })].join('\n').slice(0, 120);
  invoke('set_tray', { rgba: Array.from(g.getImageData(0, 0, S, S).data), size: S, tooltip: tip });
}

// ---------- alerts at 80 % and 95 % ----------
function alerts() {
  for (const s of states) {
    const m = Math.max(-1, ...s.buckets.map((b) => b.pct ?? -1));
    const th = m >= 95 ? 95 : m >= 80 ? 80 : 0;
    if (th > (alerted[s.id] || 0)) invoke('notify', { title: s.name, body: `Limite à ${Math.round(m)} %` });
    alerted[s.id] = th;
  }
}

// ---------- refresh loop ----------
async function refresh() {
  if (busy) return;
  busy = true;
  $('btn-refresh').classList.add('spin');
  try {
    states = await invoke('refresh');
    lastUpdate = new Date();
  } catch (e) {
    console.error(e);
  }
  busy = false;
  $('btn-refresh').classList.remove('spin');
  render(); drawTray(); alerts();
}
function schedule() {
  clearInterval(timer);
  timer = setInterval(refresh, Math.max(30, cfg.refresh_secs) * 1000);
}
async function saveCfg() {
  await invoke('save_config', { cfg });
  await refresh();
}

// ---------- modal helpers ----------
const overlay = $('overlay'), modal = $('modal');
function openModal(html) { modal.innerHTML = html; overlay.hidden = false; }
function closeModal() { overlay.hidden = true; modal.innerHTML = ''; }
overlay.addEventListener('mousedown', (e) => { if (e.target === overlay) closeModal(); });
document.addEventListener('keydown', (e) => { if (e.key === 'Escape') { if (!overlay.hidden) closeModal(); else invoke('fit', { height: document.body.scrollHeight }); } });

function swatches(selected) {
  return `<div class="swatches" id="sw">${PALETTE.map((c) => `<button class="sw${c === selected ? ' on' : ''}" data-c="${c}" style="background:${c}"></button>`).join('')}</div>`;
}
function bindSwatches() {
  document.querySelectorAll('#sw .sw').forEach((b) => (b.onclick = () => {
    document.querySelectorAll('#sw .sw').forEach((x) => x.classList.remove('on'));
    b.classList.add('on');
  }));
}
const pickedColor = () => (document.querySelector('#sw .sw.on') || {}).dataset?.c || PALETTE[0];

// ---------- edit account ----------
function openEdit(id) {
  const a = cfg.accounts.find((x) => x.id === id);
  if (!a) return;
  openModal(`<h2>Modifier le compte</h2>
    <label>Nom affiché</label><input type="text" id="f-name" value="${esc(a.name)}" maxlength="40">
    <label>Couleur</label>${swatches(a.color)}
    <div class="row"><button class="btn danger" id="f-del">Retirer</button><button class="btn" id="f-cancel">Annuler</button><button class="btn primary" id="f-ok">Enregistrer</button></div>`);
  bindSwatches();
  const inp = $('f-name'); inp.focus(); inp.select();
  const ok = async () => { const v = inp.value.trim(); if (v) a.name = v; a.color = pickedColor(); closeModal(); await saveCfg(); };
  $('f-ok').onclick = ok;
  inp.onkeydown = (e) => { if (e.key === 'Enter') ok(); };
  $('f-cancel').onclick = closeModal;
  $('f-del').onclick = async () => { cfg.accounts = cfg.accounts.filter((x) => x.id !== id); closeModal(); await saveCfg(); };
}

// ---------- add account wizard ----------
function openAdd() {
  openModal(`<h2>Ajouter un compte</h2><p>Choisis l’IA à suivre.</p>
    <div class="tiles">
      <button class="tile" id="t-claude"><b>Claude Code</b><span>Abonnement Claude : tokens et limites. Plusieurs comptes possibles.</span></button>
      <button class="tile" id="t-file"><b>Gemini (Antigravity) ou autre outil</b><span>Lit un fichier de quota que l’outil écrit (format JSON simple).</span></button>
      <button class="tile" disabled><b>API Anthropic, OpenAI, OpenRouter…</b><span>Bientôt : colle une clé en lecture seule.</span></button>
    </div>
    <div class="row"><button class="btn" id="f-cancel">Fermer</button></div>`);
  $('f-cancel').onclick = closeModal;
  $('t-claude').onclick = openAddClaude;
  $('t-file').onclick = openAddFile;
}

async function openAddClaude() {
  const found = await invoke('detect_claude');
  const used = new Set(cfg.accounts.map((a) => a.path));
  const rows = found.filter((d) => !used.has(d.path)).map((d, i) => `<div class="found"><div>${esc(d.path)}<small>${d.has_login ? 'connecté' : 'non connecté'} · ${d.has_history ? 'historique présent' : 'pas d’historique'}</small></div><button class="btn primary" data-add="${i}">Ajouter</button></div>`).join('');
  const avail = found.filter((d) => !used.has(d.path));
  openModal(`<h2>Compte Claude Code</h2>
    <p>Dossiers de connexion repérés sur cet ordinateur :</p>
    ${rows || '<p>Aucun nouveau dossier détecté.</p>'}
    <div class="sep"></div>
    <p><b>Nouveau compte</b> : l’appli crée un dossier et ouvre un terminal. Tape <code>/login</code> et connecte-toi dans ton navigateur. L’appli ne voit jamais ton mot de passe.</p>
    <label>Nom du nouveau compte</label><input type="text" id="f-new" placeholder="Ex. Pro, Client, Studio" maxlength="40">
    <div class="row"><button class="btn" id="f-back">Retour</button><button class="btn primary" id="f-create">Créer et me connecter</button></div>
    <div class="sep"></div>
    <label>Ou saisis le chemin d’un dossier existant</label><input type="text" id="f-path" placeholder="C:\\Users\\moi\\.claude-autre">
    <div class="row"><button class="btn primary" id="f-path-ok">Ajouter ce dossier</button></div>`);
  $('f-back').onclick = openAdd;
  document.querySelectorAll('[data-add]').forEach((b) => (b.onclick = () => addAccount('claude', avail[+b.dataset.add].path, avail[+b.dataset.add].label)));
  $('f-create').onclick = async () => {
    const name = $('f-new').value.trim();
    if (!name) { $('f-new').focus(); return; }
    const slug = name.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '') || 'compte';
    const path = await invoke('default_new_claude_dir', { slug });
    try { await invoke('new_claude_login', { path }); } catch (e) { alert(e); return; }
    await addAccount('claude', path, name);
  };
  $('f-path-ok').onclick = () => { const p = $('f-path').value.trim(); if (p) addAccount('claude', p, p.split(/[\\/]/).filter(Boolean).pop()); };
}

async function openAddFile() {
  const def = await invoke('default_quota_path');
  openModal(`<h2>Fichier de quota</h2>
    <p>L’appli lit un petit fichier JSON qu’un outil met à jour (ex. le script statusline d’Antigravity CLI pour Gemini).</p>
    <label>Nom du compte</label><input type="text" id="f-name" value="Gemini (Antigravity)" maxlength="40">
    <label>Chemin du fichier</label><input type="text" id="f-path" value="${esc(def)}">
    <div class="row"><button class="btn" id="f-back">Retour</button><button class="btn primary" id="f-ok">Ajouter</button></div>`);
  $('f-back').onclick = openAdd;
  $('f-ok').onclick = () => { const n = $('f-name').value.trim(), p = $('f-path').value.trim(); if (n && p) addAccount('quota-file', p, n); };
}

async function addAccount(kind, path, name) {
  const color = PALETTE[cfg.accounts.length % PALETTE.length];
  cfg.accounts.push({ id: crypto.randomUUID(), kind, name: name || 'Compte', color, path });
  closeModal();
  await saveCfg();
}

// ---------- settings ----------
async function openSettings() {
  const auto = await invoke('get_autostart');
  openModal(`<h2>Réglages</h2>
    <label class="check"><input type="checkbox" id="s-live" ${cfg.live_limits ? 'checked' : ''}><span>Limites en direct pour Claude (expérimental)<small>Lit en lecture seule le fichier de connexion de chaque compte Claude Code et interroge Anthropic pour afficher les limites 5 h / 7 jours en %. Point d’accès non documenté : peut cesser de marcher. Sans cette option, seuls les tokens locaux sont affichés.</small></span></label>
    <label class="check"><input type="checkbox" id="s-auto" ${auto ? 'checked' : ''}><span>Démarrer avec l’ordinateur</span></label>
    <label>Fréquence de mise à jour</label>
    <select id="s-freq">${[60, 120, 300, 600].map((v) => `<option value="${v}" ${cfg.refresh_secs === v ? 'selected' : ''}>${v < 120 ? 'Chaque minute' : 'Toutes les ' + v / 60 + ' minutes'}</option>`).join('')}</select>
    <div class="row"><button class="btn danger" id="s-quit">Quitter l’appli</button><button class="btn" id="s-dir">Dossier des réglages</button><button class="btn primary" id="s-ok">OK</button></div>`);
  $('s-quit').onclick = () => invoke('quit_app');
  $('s-dir').onclick = () => invoke('open_config_dir');
  $('s-ok').onclick = async () => {
    cfg.live_limits = $('s-live').checked;
    cfg.refresh_secs = +$('s-freq').value;
    await invoke('set_autostart', { on: $('s-auto').checked }).catch(() => {});
    closeModal(); schedule(); await saveCfg();
  };
}

// ---------- window height follows the content ----------
new ResizeObserver(() => invoke('fit', { height: document.body.scrollHeight })).observe(document.getElementById('panel'));

// ---------- start ----------
$('btn-refresh').onclick = refresh;
$('btn-settings').onclick = openSettings;
$('btn-add').onclick = openAdd;
(async () => {
  cfg = await invoke('get_config');
  render();
  await refresh();
  schedule();
  listen('opened', () => { closeModal(); replayBars(); refresh(); });
  listen('refresh-now', refresh);
})();
