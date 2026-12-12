export const clamp = (value, low, high) => Math.min(Math.max(value, low), high);
const clamp01 = (value) => clamp(value, 0, 1);
export const isNumber = (value) => typeof value === 'number' && !Number.isNaN(value);
export const roundTo = (value, decimals) => Number(value.toFixed(decimals));
export const clone = (value) => JSON.parse(JSON.stringify(value));

export const maxEffects = 16;

export function hertz(value) {
    return value >= 1000 ? `${roundTo(value / 1000, 2)} kHz` : `${Math.round(value)} Hz`;
}

function dbText(db) {
    if (db === null) {
        return 'off';
    }
    const rounded = Math.round(db);
    const sign = rounded > 0 ? '+' : rounded < 0 ? '−' : '';
    return `${sign}${Math.abs(rounded)} dB`;
}

export function every(perSecond) {
    const seconds = 1 / perSecond;
    return seconds >= 10 ? `${Math.round(seconds)} s` : `${seconds.toFixed(1)} s`;
}

const zeroStop = 0.04;

const control = (key, name, options) => ({ key, name, ...options });

const frequency = (color, meaning) =>
    control('frequency', 'Frequency', {
        min: 20,
        max: 20000,
        scale: 'log',
        low: 20,
        high: 20000,
        decimals: 0,
        unit: ' Hz',
        color,
        meaning,
    });

const dropoutLength = (key, name, color) =>
    control(key, name, {
        min: 0,
        max: 2000,
        scale: 'log',
        low: 1,
        high: 2000,
        decimals: 0,
        unit: ' ms',
        color,
        meaning: () => '',
    });

export const kinds = [
    {
        kind: 'highpass',
        name: 'Low cut',
        description: 'Removes the frequencies below the cutoff.',
        defaults: { frequency: 500 },
        controls: [
            frequency('--chain-teal', (value) => (value <= 20 ? 'keeps all bass' : `cuts below ${hertz(value)}`)),
        ],
        readout: (params) => `below ${hertz(params.frequency)}`,
    },
    {
        kind: 'lowpass',
        name: 'High cut',
        description: 'Removes the frequencies above the cutoff.',
        defaults: { frequency: 5000 },
        controls: [
            frequency('--chain-rose', (value) => (value >= 20000 ? 'keeps all treble' : `cuts above ${hertz(value)}`)),
        ],
        readout: (params) => `above ${hertz(params.frequency)}`,
    },
    {
        kind: 'tremolo',
        name: 'Fading',
        description: 'Makes the volume dip and swell like a drifting signal.',
        defaults: { depth: 0.3, rate: 2, jitter: 0.3 },
        controls: [
            control('depth', 'Depth', {
                min: 0,
                max: 1,
                scale: 'linear',
                low: 0,
                high: 1,
                decimals: 2,
                unit: '',
                color: '--chain-indigo',
                meaning: (value) => (value <= 0 ? 'no fading' : `dips to ${Math.round((1 - value) * 100)}%`),
            }),
            control('rate', 'Speed', {
                min: 0,
                max: 20,
                scale: 'log',
                low: 0.1,
                high: 20,
                decimals: 2,
                unit: ' Hz',
                color: '--chain-amber',
                meaning: (value) => (value <= 0 ? 'volume frozen' : `one fade every ${every(value)}`),
            }),
            control('jitter', 'Unevenness', {
                min: 0,
                max: 1,
                scale: 'linear',
                low: 0,
                high: 1,
                decimals: 2,
                unit: '',
                color: '--chain-rose',
                meaning: (value) =>
                    value <= 0 ? 'every fade the same' : `fade size ±${Math.round(Math.min(value, 0.5) * 100)}%`,
            }),
        ],
        readout: (params) =>
            `dips to ${Math.round((1 - params.depth) * 100)}% · ${params.rate > 0 ? `every ${every(params.rate)}` : 'frozen'}`,
    },
    {
        kind: 'clip',
        name: 'Clipping',
        description: 'Drive boosts the music, and the clip level squashes anything louder into distortion.',
        defaults: { pregain: 1, threshold: 0.8 },
        controls: [
            control('pregain', 'Drive', {
                min: 0,
                max: 100,
                scale: 'log',
                low: 0.1,
                high: 100,
                decimals: 2,
                unit: '×',
                color: '--chain-amber',
                meaning: (value) => {
                    if (value === 1) {
                        return 'no boost';
                    }
                    return value <= 0 ? 'silent' : dbText(20 * Math.log10(value));
                },
            }),
            control('threshold', 'Clip level', {
                min: 0,
                max: 2,
                scale: 'linear',
                low: 0,
                high: 2,
                decimals: 2,
                unit: '',
                color: '--chain-teal',
                meaning: (value) => (value <= 0 ? 'silent' : `${Math.round(value * 100)}% of full scale`),
            }),
        ],
        readout: (params) => `drive ×${params.pregain} · clip ${params.threshold}`,
    },
    {
        kind: 'bitcrush',
        name: 'Bit depth',
        description: 'Rounds every sample to a coarse step for a grainy digital sound.',
        defaults: { bits: 8 },
        controls: [
            control('bits', 'Bits', {
                min: 1,
                max: 16,
                scale: 'linear',
                low: 1,
                high: 16,
                decimals: 0,
                unit: '',
                integer: true,
                color: '--chain-violet',
                meaning: (value) => `steps of 1/${2 ** (value - 1)}`,
            }),
        ],
        readout: (params) => `${params.bits} bits`,
    },
    {
        kind: 'dropout',
        name: 'Dropouts',
        description: 'Cuts the sound to silence for short moments.',
        defaults: { probability: 0.1, min_ms: 25, max_ms: 100 },
        controls: [
            control('probability', 'Rate', {
                min: 0,
                max: 1,
                scale: 'linear',
                low: 0,
                high: 1,
                decimals: 2,
                unit: '/s',
                color: '--chain-indigo',
                meaning: (value) => (value <= 0 ? 'no dropouts' : `about one every ${every(value)}`),
            }),
            dropoutLength('min_ms', 'Shortest', '--chain-teal'),
            dropoutLength('max_ms', 'Longest', '--chain-rose'),
        ],
        readout: (params) =>
            params.probability > 0
                ? `one every ${every(params.probability)} · ${params.min_ms}–${params.max_ms} ms`
                : 'no dropouts',
    },
];

const mixControl = control('mix', 'Mix', {
    min: 0,
    max: 1,
    scale: 'linear',
    low: 0,
    high: 1,
    decimals: 2,
    unit: '',
    color: '--chain-violet',
    onEffect: true,
    meaning: (value) => {
        if (value <= 0) {
            return 'effect off';
        }
        return value >= 1 ? 'fully wet' : `${Math.round(value * 100)}% effect`;
    },
});

export const sourceKinds = [
    { kind: 'white_noise', name: 'White noise' },
    { kind: 'pink_noise', name: 'Pink noise' },
    { kind: 'brown_noise', name: 'Brown noise' },
];

export const sourceName = (source) => sourceKinds.find((entry) => entry.kind === source.kind)?.name ?? source.kind;

export const sourceLevel = control('level', 'Level', {
    min: 0,
    max: 2,
    scale: 'linear',
    low: 0,
    high: 2,
    decimals: 2,
    unit: '',
    color: '--chain-amber',
    onSource: true,
    meaning: (value) => (value <= 0 ? 'silent' : `${Math.round(value * 100)}% of full scale`),
});

export const newSource = (kind) => ({ kind, level: 0.5, params: {} });

export const kindOf = (effect) => kinds.find((entry) => entry.kind === effect.kind);

export const controlsOf = (effect) => [...kindOf(effect).controls, mixControl];

export function readControl(effect, spec) {
    if (spec.onSource) {
        return effect.level;
    }
    return spec.onEffect ? (effect.mix ?? 1) : effect.params[spec.key];
}

export function writeControl(effect, spec, value) {
    if (spec.onSource) {
        effect.level = value;
    } else if (spec.onEffect) {
        if (value === 1) {
            delete effect.mix;
        } else {
            effect.mix = value;
        }
    } else {
        effect.params[spec.key] = value;
    }
}

const allowsZero = (spec) => spec.scale === 'log' && spec.min <= 0;

export function toPosition(spec, value) {
    if (!isNumber(value)) {
        return 0;
    }
    if (spec.scale === 'linear') {
        return clamp01((value - spec.low) / (spec.high - spec.low));
    }
    if (value <= 0) {
        return 0;
    }
    const t = clamp01(Math.log(value / spec.low) / Math.log(spec.high / spec.low));
    return allowsZero(spec) ? zeroStop + (1 - zeroStop) * t : t;
}

export function fromPosition(spec, position) {
    const t = clamp01(position);
    let value;
    if (spec.scale === 'linear') {
        value = spec.low + t * (spec.high - spec.low);
    } else if (allowsZero(spec) && t < zeroStop / 2) {
        value = 0;
    } else {
        const stretched = allowsZero(spec) ? clamp01((t - zeroStop) / (1 - zeroStop)) : t;
        value = spec.low * (spec.high / spec.low) ** stretched;
    }
    if (spec.integer || (spec.scale !== 'linear' && value >= 100)) {
        return Math.round(value);
    }
    return roundTo(value, spec.decimals);
}

export function formatValue(spec, value) {
    return isNumber(value) ? `${roundTo(value, spec.decimals)}${spec.unit}` : '—';
}

export function limitText(spec) {
    return `${spec.onEffect || spec.onSource ? '' : 'params.'}${spec.key} · server limit ${spec.min}–${spec.max}`;
}

export function keepOrdered(params, spec, value) {
    if (spec.key === 'min_ms' && isNumber(params.max_ms)) {
        return Math.min(value, params.max_ms);
    }
    if (spec.key === 'max_ms' && isNumber(params.min_ms)) {
        return Math.max(value, params.min_ms);
    }
    return value;
}

export const slot = (index, key) => `${index}.${key}`;

function controlError(spec, value) {
    if (!isNumber(value)) {
        return `${spec.name} needs a number.`;
    }
    if (spec.integer && !Number.isInteger(value)) {
        return `${spec.name} must be a whole number.`;
    }
    if (value < spec.min || value > spec.max) {
        return `${spec.name} must be between ${spec.min} and ${spec.max}.`;
    }
    return null;
}

export const sourceSlot = (index) => slot(`source-${index}`, 'level');

export function sourceErrors(sources) {
    return sources.flatMap((source, index) => {
        const text = controlError(sourceLevel, source.level);
        return text === null ? [] : [{ ids: [sourceSlot(index)], text: `Source ${index + 1}: ${text}` }];
    });
}

export function describeSourceChanges(saved, current) {
    const describe = (source) => (source ? `${sourceName(source)} ${formatValue(sourceLevel, source.level)}` : 'none');
    const rows = [];
    for (let index = 0; index < Math.max(saved.length, current.length); index++) {
        const was = describe(saved[index]);
        const now = describe(current[index]);
        if (was !== now) {
            rows.push({ label: `Source ${index + 1}`, was, now });
        }
    }
    return rows.length > 0 ? [{ key: 'sources', status: 'changed', title: 'Sources', rows }] : [];
}

export function formErrors(form) {
    const errors = form.effects.flatMap((effect, index) => {
        const { params } = effect;
        const found = controlsOf(effect)
            .map((spec) => ({ ids: [slot(index, spec.key)], text: controlError(spec, readControl(effect, spec)) }))
            .filter(({ text }) => text !== null)
            .map((error) => ({ ...error, text: `${kindOf(effect).name} ${index + 1}: ${error.text}` }));
        if (effect.kind === 'dropout' && params.min_ms > params.max_ms) {
            found.push({
                ids: [slot(index, 'min_ms'), slot(index, 'max_ms')],
                text: `${kindOf(effect).name} ${index + 1}: Shortest must not be longer than Longest.`,
            });
        }
        return found;
    });
    return [...sourceErrors(form.sources), ...errors];
}

export const isOff = (effect) => effect.restoreMix !== undefined;

export const withoutLocal = (effects) => effects.map(({ restoreMix, ...saved }) => saved);

export function offErrors(form) {
    return form.effects
        .map((effect, index) => ({ effect, index }))
        .filter(({ effect }) => isOff(effect))
        .map(({ effect, index }) => ({
            ids: [slot(index, 'mix')],
            text: `${kindOf(effect).name} ${index + 1} is powered off, and a saved preset cannot store that. Switch it on, remove it, or set its Mix to 0% to save.`,
        }));
}

export function unusedName(taken, kind) {
    let name = kind;
    for (let n = 2; taken.includes(name); n++) {
        name = `${kind}_${n}`;
    }
    return name;
}

export function newEffect(kind, taken) {
    return { name: unusedName(taken, kind), kind, params: clone(kindOf({ kind }).defaults) };
}

export const effectNames = (form) => [...form.effects.map((effect) => effect.name), ...Object.keys(form.bypassed)];

export function chainForm(preset) {
    const effects = preset.effects ?? {};
    const chain = preset.chain ?? [];
    return {
        effects: chain.map((name) => ({ name, ...clone(effects[name]) })),
        bypassed: Object.fromEntries(
            Object.entries(effects)
                .filter(([name]) => !chain.includes(name))
                .map(([name, entry]) => [name, clone(entry)]),
        ),
    };
}

export function chainBody(form) {
    const chained = withoutLocal(form.effects).map(({ name, ...entry }) => [name, entry]);
    return {
        effects: { ...clone(form.bypassed), ...Object.fromEntries(chained) },
        chain: form.effects.map((effect) => effect.name),
    };
}

const sameValue = (a, b) => JSON.stringify(a) === JSON.stringify(b);

function matchEffects(saved, current) {
    const matches = new Map();
    const taken = new Set();
    const claim = (index, savedIndex) => {
        matches.set(index, savedIndex);
        taken.add(savedIndex);
    };
    current.forEach((effect, index) => {
        if (saved[index] && sameValue(saved[index], effect)) {
            claim(index, index);
        }
    });
    const pairUp = (fits) => {
        current.forEach((effect, index) => {
            const candidates = Array.from(saved.keys()).filter(
                (savedIndex) => !taken.has(savedIndex) && fits(saved[savedIndex], effect),
            );
            if (!matches.has(index) && candidates.length > 0) {
                claim(
                    index,
                    candidates.reduce((best, next) => (Math.abs(next - index) < Math.abs(best - index) ? next : best)),
                );
            }
        });
    };
    pairUp(sameValue);
    pairUp((old, effect) => old.kind === effect.kind);
    return matches;
}

function unmovedIndexes(matches) {
    const pairs = [...matches].sort((a, b) => a[0] - b[0]);
    const best = pairs.map(() => ({ length: 1, previous: -1 }));
    pairs.forEach(([, savedIndex], at) => {
        for (let before = 0; before < at; before++) {
            if (pairs[before][1] < savedIndex && best[before].length + 1 > best[at].length) {
                best[at] = { length: best[before].length + 1, previous: before };
            }
        }
    });
    const unmoved = new Set();
    let cursor = best.reduce((top, entry, index) => (entry.length > best[top].length ? index : top), 0);
    while (pairs.length > 0 && cursor !== -1) {
        unmoved.add(pairs[cursor][0]);
        cursor = best[cursor].previous;
    }
    return unmoved;
}

export function describeChanges(saved, current) {
    const matches = matchEffects(saved, current);
    const unmoved = unmovedIndexes(matches);
    const matchedSaved = new Set(matches.values());
    const changes = [];
    saved.forEach((effect, index) => {
        if (!matchedSaved.has(index)) {
            changes.push({
                key: `removed-${index}`,
                status: 'removed',
                title: `${kindOf(effect).name} ${index + 1}`,
                rows: [],
            });
        }
    });
    current.forEach((effect, index) => {
        const name = kindOf(effect).name;
        if (!matches.has(index)) {
            changes.push({ key: `added-${index}`, status: 'added', title: `${name} at ${index + 1}`, rows: [] });
            return;
        }
        const old = saved[matches.get(index)];
        const rows = controlsOf(effect)
            .filter((spec) => !sameValue(readControl(old, spec), readControl(effect, spec)))
            .map((spec) => ({
                label: spec.name,
                was: formatValue(spec, readControl(old, spec)),
                now: formatValue(spec, readControl(effect, spec)),
            }));
        if (rows.length > 0) {
            changes.push({ key: `changed-${index}`, status: 'changed', title: `${name} ${index + 1}`, rows });
        }
        if (!unmoved.has(index)) {
            changes.push({
                key: `moved-${index}`,
                status: 'moved',
                title: name,
                rows: [{ label: 'Position', was: String(matches.get(index) + 1), now: String(index + 1) }],
            });
        }
    });
    return changes;
}

export function liveEdits(before, after) {
    const shared = Math.min(before.length, after.length);
    const edits = [];
    for (let index = 0; index < shared; index++) {
        if (JSON.stringify(before[index]) !== JSON.stringify(after[index])) {
            const sameKind = before[index].kind === after[index].kind;
            edits.push({ op: sameKind ? 'set_params' : 'replace', index, ...after[index] });
        }
    }
    for (let index = shared; index < after.length; index++) {
        edits.push({ op: 'add', index, ...after[index] });
    }
    for (let index = before.length - 1; index >= shared; index--) {
        edits.push({ op: 'remove', index });
    }
    return edits;
}
