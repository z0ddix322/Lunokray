// From linux/gnome: node --experimental-default-type=module --test tests/model.test.mjs
import assert from 'node:assert/strict';
import test from 'node:test';
import {BLOCKS, blockOrder, blockStyles, caps, dockPins, dropPosition, GROUP_COUNT, GROUP_LIMIT,
    groupItems, groupSlots, locale, monthGrid, palette, parseFiles, positionPopup, preferredPlayer,
    rankApps, searchable, STYLES} from '../model.js';

test('locale follows language priority, manual overrides and English fallback', () => {
    assert.equal(locale('auto', ['ru_RU.UTF-8', 'en']), 'ru');
    assert.equal(locale('auto', ['zh-Hans', 'ru']), 'zh');
    assert.equal(locale('en', ['ru']), 'en');
    assert.equal(locale('auto', ['uk', 'ru']), 'ru');
    assert.equal(locale('auto', ['fi', 'C']), 'en');
});

test('reject malformed colors and generate readable foregrounds', () => {
    assert.equal(palette('invalid').hex, '#0c0c14');
    assert.equal(palette('#123456; color: red').hex, '#0c0c14');
    assert.equal(palette('#fffffe').ink, '#12131b');
    assert.equal(palette('#0c0c14').ink, '#f8f8ff');
    assert.equal(palette('#20355b').fill(77), 'rgba(32,53,91,0.77)');
    assert.equal(palette('#000000').fill(-10), 'rgba(0,0,0,0)');
    assert.equal(palette('#FFFFFF').fill(133), 'rgba(255,255,255,1)');
});

test('capsules have a stable customizable order with no duplicates or hidden entries', () => {
    assert.deepEqual(blockOrder([]), BLOCKS);
    assert.deepEqual(blockOrder(['clock', 'media', 'clock', 'invalid']), ['clock', 'media', 'apps', 'system']);
    assert.deepEqual(blockOrder(null), BLOCKS);
    assert.deepEqual(blockOrder([...BLOCKS].reverse()), [...BLOCKS].reverse());
});

test('each palette has readable labels and optional capsule overrides stay private', () => {
    assert.equal(STYLES.length, 7);
    for (const [, color, accent] of STYLES) {
        assert.equal(palette(color).hex, color);
        assert.equal(palette(accent).hex, accent);
        assert.notEqual(palette(color).ink, palette(accent).ink);
    }
    const styles = blockStyles('#111111', 87, {
        clock: ['#ffffff', 62], media: ['#333333', -3], system: ['broken', 95],
    });
    assert.equal(styles.clock.theme.ink, '#12131b');
    assert.equal(styles.clock.opacity, 62);
    assert.ok(styles.clock.custom);
    for (const key of ['apps', 'media', 'system']) {
        assert.equal(styles[key].theme.hex, '#111111');
        assert.equal(styles[key].opacity, 87);
        assert.ok(!styles[key].custom);
    }
});

test('drag insertion counts the removed icon only when it preceded the drop', () => {
    const original = ['a', 'b', 'c', 'd'];
    function dropped(id, gap) {
        return dockPins(original, id, dropPosition(original, id, gap));
    }
    assert.deepEqual(dropped('a', 3), ['b', 'c', 'a', 'd']);
    assert.deepEqual(dropped('a', 4), ['b', 'c', 'd', 'a']);
    assert.deepEqual(dropped('c', 1), ['a', 'c', 'b', 'd']);
    assert.deepEqual(dropped('c', 2), original);
    assert.deepEqual(dropped('c', 3), original);
    assert.deepEqual(dropped('x', 2), ['a', 'b', 'x', 'c', 'd']);
    assert.deepEqual(dockPins(original, 'c', null), ['a', 'b', 'd']);
    assert.deepEqual(dockPins(['a', 'a', 'b'], 'c', 15), ['a', 'b', 'c']);
    assert.deepEqual(original, ['a', 'b', 'c', 'd']);
});

test('workspace settings preserve assignments, bound lists and deduplicate desktop IDs', () => {
    const many = Array.from({length: 80}, (_, i) => i + '.desktop');
    const slots = groupSlots([
        ['  Рабочий\nнабор  ', ['x.desktop', 'y.desktop', 'x.desktop', '', '/tmp/z.desktop']],
        null,
        ['中文'.repeat(60), many],
        ['Missing', ['abc', null, 2]],
    ]);
    assert.equal(slots.length, GROUP_COUNT);
    assert.deepEqual(slots[0], {name: 'Рабочий набор', ids: ['x.desktop', 'y.desktop']});
    assert.deepEqual(slots[1], {name: '', ids: []});
    assert.equal(slots[2].name.length, 36);
    assert.deepEqual(slots[2].ids, many.slice(0, GROUP_LIMIT));
    assert.deepEqual(slots[3], {name: '', ids: []});
    assert.deepEqual(slots[8], {name: '', ids: []});
    assert.deepEqual(groupSlots(slots.map(({name, ids}) => [name, ids])), slots);
});

test('workspace launch order skips unauthorized, unavailable and duplicate apps', () => {
    const records = ['a.desktop', 'b.desktop', 'c.desktop'].map(id => ({app: {get_id: () => id}}));
    const selected = ['b.desktop', 'missing.desktop', 'a.desktop', 'b.desktop'];
    assert.deepEqual(groupItems(records, selected), [records[1], records[0]]);
    assert.deepEqual(groupItems([], selected), []);
});

test('capsules fit narrow and wide layouts with large icons, battery and seconds', () => {
    for (const width of [320, 420, 540, 640, 760, 800, 820, 1024, 1366, 1920, 3440]) {
        for (const count of [0, 1, 3, 5, 6, 12, 31, 80]) {
            for (const size of [36, 46, 64, 84]) {
                for (const enabled of [false, true]) {
                    const c = caps(width, count, {height: size, icon: size, gap: 24,
                        player: enabled, battery: enabled, seconds: enabled, clock24: !enabled});
                    assert.ok(c.icon <= size - 12);
                    assert.ok(c.visible >= 0 && c.visible <= count);
                    assert.equal(c.overflow, c.visible < count);
                    const controls = 1 + Number(c.search) + Number(c.overview) + Number(c.groups);
                    const slots = c.visible + Number(c.slots > 0 && c.overflow);
                    const sections = [c.media, c.system, c.clock].filter(Boolean);
                    const total = 12 + controls * c.tools + (slots > 0 ? 9 : 0) +
                        slots * c.step + sections.reduce((sum, w) => sum + w + c.gap, 0);
                    assert.ok(total <= width, JSON.stringify({width, count, size, total, c}));
                }
            }
        }
    }
});

test('desktop contains no battery indicator reservation, laptop preserves the control', () => {
    const common = {height: 46, icon: 28, gap: 8, player: true, seconds: false};
    const pc = caps(1920, 7, {...common, battery: false});
    const laptop = caps(1920, 7, {...common, battery: true});
    assert.equal(laptop.system - pc.system, pc.small * 2);
    assert.ok(pc.date && pc.search && pc.overview && pc.media >= 140);
    assert.ok(!pc.overflow);
    assert.ok(caps(1920, 7, {...common, clock24: false}).clock > pc.clock);
    assert.equal(caps(1920, 7, {...common, player: false}).media, 0);
});

test('calendar handles Sunday and Monday starts, leap years, cross-year rollover', () => {
    assert.equal(monthGrid(2024, 1, false).filter(Boolean).length, 29);
    assert.equal(monthGrid(2023, 1, true).filter(Boolean).length, 28);
    assert.equal(monthGrid(2023, 0, true)[0], 1);
    assert.equal(monthGrid(2023, 0, false)[6], 1);
    assert.deepEqual(monthGrid(2023, 12, false), monthGrid(2024, 0, false));
    assert.deepEqual(monthGrid(2025, -1, false), monthGrid(2024, 11, false));
});

test('search ranks exact, prefix, substring and keyword matches without mutation', () => {
    const rows = ['Browser', 'Fire', 'Firefox', 'Powerfire', 'Ёлка', '音乐'];
    const catalog = rows.map(name => ({
        name, label: searchable(name), match: searchable(name + (name === 'Browser' ? ' fire' : '')),
    }));
    assert.deepEqual(rankApps(catalog, 'FIRE').map(i => i.name), ['Fire', 'Firefox', 'Powerfire', 'Browser']);
    assert.equal(rankApps(catalog, 'елка')[0].name, 'Ёлка');
    assert.equal(rankApps(catalog, '音')[0].name, '音乐');
    assert.equal(rankApps(catalog, 'Fire browser')[0].name, 'Browser');
    assert.deepEqual(rankApps(catalog, '').map(i => i.name), rows);
});

test('helper output is bounded, validates paths and keeps control characters out of labels', () => {
    const items = parseFiles([
        'invalid json', '{"directory":false}', '{"directory":true,"path":"relative/file"}',
        '{"directory":false,"path":"/tmp/invalid\\u0000file"}',
        '{"directory":false,"path":"/A/Ёлка\\n2026.txt"}',
        '{"directory":true,"path":"/音乐"}',
        '{"directory":false,"path":"/beyond-limit"}',
    ].join('\n'), 2);
    assert.deepEqual(items, [
        {path: '/A/Ёлка\n2026.txt', name: 'Ёлка 2026.txt', folder: '/A', directory: false},
        {path: '/音乐', name: '音乐', folder: '/', directory: true},
    ]);
});

test('search preserves unusual real filenames while rendering them as single-line labels', () => {
    const path = '/a\u001bb/✅\u2028报告.txt';
    const line = JSON.stringify({path, directory: false});
    assert.deepEqual(parseFiles(line), [
        {path, folder: '/a b', name: '✅ 报告.txt', directory: false},
    ]);
    assert.deepEqual(parseFiles(line, 0), []);
    assert.deepEqual(parseFiles(line, -2), []);
    assert.equal(parseFiles((line + '\n').repeat(150), 200).length, 100);
    assert.deepEqual(parseFiles('{"path":"/tmp/","directory":true}'), []);
});

test('player selection follows playback until the user picks a source', () => {
    const devices = [
        {name: 'closed'},
        {name: 'paused', paused: true},
        {name: 'playing', playing: true},
    ];
    assert.equal(preferredPlayer(devices, '').name, 'playing');
    assert.equal(preferredPlayer(devices, 'paused').name, 'paused');
    assert.equal(preferredPlayer(devices.slice(0, 2), 'playing').name, 'paused');
    assert.equal(preferredPlayer([], ''), null);
});

test('popover clamping works on displays left of and above the primary monitor', () => {
    const monitor = {x: -1600, y: -300, width: 1600, height: 900};
    assert.deepEqual(positionPopup(monitor, -1600, 550, 384, 310, 8), [-1592, 232]);
    assert.deepEqual(positionPopup(monitor, -2, 550, 384, 310, 8), [-392, 232]);
    assert.deepEqual(positionPopup(monitor, -640, 550, 384, 880, 8), [-832, -292]);
});
