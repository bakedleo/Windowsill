/* Windowsill: a dashboard card with the timers of all PCs. It is there only while one runs. */

const STYLE = `
  ha-card { padding: 12px 16px; display: flex; flex-direction: column; gap: 14px; }
  .head { display: flex; align-items: center; gap: 12px; }
  ha-icon { color: var(--primary-color); flex: none; }
  .words { flex: 1; min-width: 0; }
  .name { font-weight: 500; color: var(--primary-text-color); }
  .name, .where { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .where { font-size: 12px; color: var(--secondary-text-color); }
  .left { font-size: 22px; font-variant-numeric: tabular-nums; color: var(--primary-text-color); }
  .bar { height: 4px; border-radius: 2px; margin-top: 8px; background: var(--divider-color); overflow: hidden; }
  .bar div { height: 100%; border-radius: 2px; background: var(--primary-color); }
  .paused ha-icon, .paused .left { color: var(--secondary-text-color); }
  .paused .bar div { background: var(--secondary-text-color); }
`;

const two = (n) => String(n).padStart(2, "0");

function clock(seconds) {
  const [h, m, s] = [Math.floor(seconds / 3600), Math.floor(seconds / 60) % 60, seconds % 60];
  return h ? `${h}:${two(m)}:${two(s)}` : `${m}:${two(s)}`;
}

function length(seconds) {
  const parts = [
    [Math.floor(seconds / 3600), "hour"],
    [Math.floor(seconds / 60) % 60, "minute"],
    [seconds % 60, "second"],
  ];
  return parts.filter(([n]) => n).map(([n, what]) => `${n} ${what}${n === 1 ? "" : "s"}`).join(" ");
}

/* A name may be anything somebody said: it only ever becomes text, never markup. */
function part(kind, parent, className) {
  const e = document.createElement(kind);
  if (className) e.className = className;
  parent.append(e);
  return e;
}

class WindowsillTimersCard extends HTMLElement {
  constructor() {
    super();
    this.connectedWhileHidden = true;
    this._rows = new Map();
    const root = this.attachShadow({ mode: "open" });
    part("style", root).textContent = STYLE;
    this._card = part("ha-card", root);
  }

  setConfig(config) {
    this._config = config;
  }

  set hass(hass) {
    const before = this._hass;
    this._hass = hass;
    if (before && before.entities === hass.entities && this._sensors?.every((id) => before.states[id] === hass.states[id])) return;
    this._sensors = Object.values(hass.entities)
      .filter((e) => e.platform === "windowsill" && e.translation_key === "timers")
      .map((e) => e.entity_id);
    this._timers = this._sensors.flatMap((id) => {
      const device = hass.devices[hass.entities[id].device_id];
      const where = device ? device.name_by_user || device.name : "";
      return (hass.states[id]?.attributes.timers ?? []).map((t) => ({ ...t, where }));
    });
    this._show();
  }

  /* While the dashboard is being edited, it can be seen and moved. */
  set preview(on) {
    this._preview = on;
    if (this._timers) this._show();
  }

  connectedCallback() {
    this._clock ??= setInterval(() => this._timers?.length && this._show(), 1000);
    if (this._timers) this._show();
  }

  disconnectedCallback() {
    clearInterval(this._clock);
    this._clock = undefined;
  }

  _show() {
    const now = Date.now();
    const timers = this._timers.map((t) => {
      const left = t.ends ? (Date.parse(t.ends) - now) / 1000 : t.left;
      return { ...t, paused: !t.ends, left: Math.max(0, Math.ceil(left)) };
    });
    timers.sort((a, b) => a.left - b.left);
    for (const [id, row] of this._rows) {
      if (!timers.some((t) => t.id === id)) {
        row.all.remove();
        this._rows.delete(id);
      }
    }
    timers.forEach((t, i) => {
      if (!this._rows.has(t.id)) this._rows.set(t.id, this._row());
      const row = this._rows.get(t.id);
      if (this._card.children[i] !== row.all) this._card.insertBefore(row.all, this._card.children[i] ?? null);
      row.all.classList.toggle("paused", t.paused);
      row.icon.setAttribute("icon", t.paused ? "mdi:timer-pause-outline" : "mdi:timer-outline");
      row.name.textContent = t.name.charAt(0).toUpperCase() + t.name.slice(1) || `Timer for ${length(t.total)}`;
      row.where.textContent = t.paused ? `${t.where}, paused` : t.where;
      row.left.textContent = clock(t.left);
      row.bar.style.width = `${Math.min(100, (100 * t.left) / Math.max(1, t.total))}%`;
    });
    const hide = !timers.length && !this._preview;
    if (!timers.length && !hide) this._card.textContent = "Timers of your PCs show up here while they run.";
    else if (this._card.firstChild?.nodeType === Node.TEXT_NODE) this._card.firstChild.remove();
    if (hide !== this.hidden) {
      this.hidden = hide;
      this.style.display = hide ? "none" : "";
      this.dispatchEvent(new CustomEvent("card-visibility-changed", { detail: { value: !hide }, bubbles: true, composed: true }));
    }
  }

  _row() {
    const all = part("div", this._card);
    const head = part("div", all, "head");
    const icon = part("ha-icon", head);
    const words = part("div", head, "words");
    const name = part("div", words, "name");
    const where = part("div", words, "where");
    const left = part("div", head, "left");
    const bar = part("div", part("div", all, "bar"));
    return { all, icon, name, where, left, bar };
  }

  getCardSize() {
    return Math.max(1, this._rows.size);
  }

  getGridOptions() {
    return { columns: 12, min_columns: 6 };
  }
}

if (!customElements.get("windowsill-timers-card")) {
  customElements.define("windowsill-timers-card", WindowsillTimersCard);
  window.customCards = window.customCards || [];
  window.customCards.push({
    type: "windowsill-timers-card",
    name: "Windowsill timers",
    description: "The timers of your PCs with the time that is left. It is there only while one runs.",
    preview: false,
  });
}
