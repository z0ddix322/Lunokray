// Pure models. All geometry is in logical pixels until it reaches Clutter.
export const clamp = (n, min, max) => Math.max(min, Math.min(n, max));

export const BLOCKS = ['apps', 'media', 'system', 'clock'];
export const STYLES = [
    ['Lunokray', '#131625', '#b397f9'],
    ['Graphite', '#17171b', '#dee5fa'],
    ['Arctic', '#103448', '#77c8ff'],
    ['Plum', '#351b45', '#ff99bf'],
    ['Amber', '#3b241b', '#ffd184'],
    ['Pine', '#103932', '#7cdbc8'],
    ['Ink', '#080b17', '#94b2ff'],
];

export function blockOrder(order) {
    const requested = Array.isArray(order) ? order.filter(key => BLOCKS.includes(key)) : [];
    return [...new Set([...requested, ...BLOCKS])];
}

export function blockStyles(background, opacity, overrides) {
    const base = palette(background);
    return Object.fromEntries(BLOCKS.map(key => {
        const [hex, alpha] = Array.isArray(overrides?.[key]) ? overrides[key] : [];
        const custom = typeof hex === 'string' && /^#[\da-f]{6}$/i.test(hex) &&
            Number.isInteger(alpha) && alpha >= 0 && alpha <= 100;
        return [key, custom
            ? {theme: palette(hex), opacity: alpha, custom}
            : {theme: base, opacity, custom}];
    }));
}

export function palette(value, fallback = '#0c0c14') {
    const hex = /^#[\da-f]{6}$/i.test(value) ? value : fallback;
    const rgb = hex.slice(1).match(/../g).map(s => parseInt(s, 16));
    const bright = 299 * rgb[0] + 587 * rgb[1] + 114 * rgb[2] > 145000;
    return {
        hex,
        bright,
        ink: bright ? '#12131b' : '#f8f8ff',
        muted: bright ? '#353648' : '#c6c6d9',
        fill: percent => 'rgba(' + rgb.join(',') + ',' + clamp(percent, 0, 100) / 100 + ')',
    };
}

export function locale(code, systemLanguages) {
    if (['en', 'ru', 'zh'].includes(code))
        return code;
    for (const language of systemLanguages) {
        const name = language.toLowerCase().split(/[-_.@]/)[0];
        if (['en', 'ru', 'zh'].includes(name))
            return name;
    }
    return 'en';
}

export function dockPins(source, id, index) {
    const others = [...new Set(source)].filter(key => key !== id);
    if (index !== null)
        others.splice(clamp(index, 0, others.length), 0, id);
    return others;
}

// Drop positions are boundaries in the original sequence. Removing a favorite
// to the left shifts the boundary before inserting the dragged item.
export function dropPosition(ids, id, boundary) {
    const from = ids.indexOf(id);
    return boundary - (from >= 0 && from < boundary ? 1 : 0);
}

export function caps(width, count, opts) {
    const height = clamp(opts.height, 36, 84);
    const icon = clamp(opts.icon, 18, height - 12);
    const step = Math.max(icon + 10, height - 8);
    const small = clamp(Math.round(height * 0.72), 28, 46);
    const gap = opts.gap;
    const tools = Math.max(34, height - 6);
    let date = width >= 820;
    let search = width >= 630;
    let overview = width >= 760;
    let groups = width >= 920;
    let media = opts.player ? clamp(Math.round(width * 0.19), 170, 300) : 0;
    let system = 12 + small * (opts.battery ? 4 : 2);
    let clock = (opts.seconds ? 84 : 62) + (opts.clock24 === false ? 30 : 0) + (date ? 76 : 0);
    const capacity = () => Math.floor((width - 32 - gap * (
        Number(media > 0) + Number(system > 0) + Number(clock > 0)) -
        media - system - clock - tools * (1 + Number(search) + Number(overview) + Number(groups)) - 26) / step);
    const required = Math.min(5, count);
    if (capacity() < required)
        groups = false;
    if (capacity() < required && media)
        media = small + 14;
    if (capacity() < required && date) {
        clock -= 76;
        date = false;
    }
    if (capacity() < required)
        overview = false;
    if (capacity() < required)
        search = false;
    if (capacity() < 2)
        media = 0;
    if (capacity() < 1)
        system = 0;
    if (capacity() < 1)
        clock = 0;
    const slots = Math.max(0, capacity());
    return {
        height, icon, gap, step, small, tools, media, system, clock,
        date, search, overview, groups, slots, overflow: slots < count,
        visible: slots < count ? Math.max(0, slots - 1) : count,
    };
}

export const GROUP_COUNT = 9;
export const GROUP_LIMIT = 48;

// Preserve empty slots. Removing workspace 2 must not redirect Super+Alt+3.
export function groupSlots(input) {
    return Array.from({length: GROUP_COUNT}, (_, index) => {
        const [title, raw] = Array.isArray(input?.[index]) ? input[index] : [];
        const name = typeof title === 'string'
            ? Array.from(title.replace(/[\x00-\x1f\x7f]/g, ' ').trim()).slice(0, 36).join('') : '';
        const ids = new Set();
        for (const id of Array.isArray(raw) ? raw : []) {
            if (typeof id === 'string' && id.endsWith('.desktop') && !/[/\x00-\x1f\x7f]/.test(id))
                ids.add(id);
            if (ids.size >= GROUP_LIMIT)
                break;
        }
        return {name: ids.size ? name : '', ids: [...ids]};
    });
}

// Never run commands from settings. Only resolve installed and permitted apps.
export function groupItems(catalog, ids) {
    const apps = new Map(catalog.map(item => [item.app.get_id(), item]));
    return [...new Set(ids)].map(id => apps.get(id)).filter(Boolean);
}

export function monthGrid(year, month, sundayFirst) {
    const first = new Date(year, month, 1, 12);
    const offset = (first.getDay() + (sundayFirst ? 0 : 6)) % 7;
    const last = new Date(year, month + 1, 0, 12).getDate();
    return Array.from({length: 42}, (_, i) =>
        i < offset || i >= last + offset ? 0 : i - offset + 1);
}

export function searchable(value) {
    return value.normalize('NFKC').toLowerCase().replaceAll('ё', 'е');
}

export function rankApps(items, query) {
    const q = searchable(query).trim();
    if (!q)
        return items;
    const tokens = q.split(/\s+/);
    const scored = [];
    for (const item of items) {
        if (!tokens.every(t => item.match.includes(t)))
            continue;
        const score = item.label === q ? 0 : item.label.startsWith(q) ? 1
            : item.label.includes(q) ? 2 : 3;
        scored.push({item, score});
    }
    return scored.sort((a, b) => a.score - b.score).map(row => row.item);
}

export function parseFiles(output, limit = 8) {
    const result = [];
    if (!Number.isInteger(limit) || limit < 1)
        return result;
    const maximum = Math.min(100, limit);
    const display = text => text.replace(/[\x00-\x1f\x7f-\x9f\u2028\u2029]/g, ' ');
    for (const line of output.split('\n')) {
        if (!line || line.length > 32768)
            continue;
        try {
            const {path, directory} = JSON.parse(line);
            if (typeof path !== 'string' || path.length < 2 || !path.startsWith('/') ||
                path.includes('\0') || path.endsWith('/') || typeof directory !== 'boolean')
                continue;
            const sep = path.lastIndexOf('/');
            result.push({
                path, directory,
                name: display(path.slice(sep + 1)),
                folder: display(path.slice(0, sep) || '/'),
            });
            if (result.length === maximum)
                break;
        } catch {
            // An incomplete final line is possible when a helper exits early.
        }
    }
    return result;
}

export function preferredPlayer(players, selection) {
    const chosen = players.find(p => p.name === selection);
    if (chosen)
        return chosen;
    return players.find(p => p.playing) ?? players.find(p => p.paused) ?? players[0] ?? null;
}

export function positionPopup(monitor, x, bottom, width, height, margin) {
    const left = monitor.x + margin;
    return [
        Math.round(clamp(x - width / 2, left, monitor.x + monitor.width - width - margin)),
        Math.round(Math.max(monitor.y + margin, bottom - height - margin)),
    ];
}
