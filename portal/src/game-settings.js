import {
    blankValue,
    isGuildType,
    isList,
    namedKinds,
    slotType,
    typedFits,
    typeKey,
    valueKinds,
    valueTypes,
} from './game-editor-model.js';

export const startingSettings = ({ settings }) =>
    Object.fromEntries(settings.map(({ name, type, default: start }) => [name, start ?? blankValue(type)]));

const isMissing = (value, type) => isGuildType(type) && (value === null || value.length === 0);

export const settingsFilledIn = ({ game, settings }) =>
    game.settings.every(({ name, type }) => !isMissing(settings[name], type) && typedFits(settings[name], type));

function valueLabel({ name, type }) {
    const { unit } = valueTypes[typeKey(type)];
    return unit ? `${name} (${unit})` : name;
}

export const settingLabel = (setting) => `${valueLabel(setting)}${isGuildType(setting.type) ? ' (required)' : ''}`;

function typedText(value) {
    if (typeof value === 'boolean') {
        return value ? 'yes' : 'no';
    }
    return typeof value === 'string' ? `"${value}"` : String(value);
}

export function valueText(value, type, guildChoices = {}) {
    if (isList(type)) {
        return value.length === 0
            ? '(empty)'
            : value.map((item) => valueText(item, type.list, guildChoices)).join(', ');
    }
    if (value === '' || value === null) {
        return '(empty)';
    }
    const key = typeKey(type);
    if (key === 'time') {
        return new Date(value).toLocaleString();
    }
    const known = guildChoices[key]?.find((choice) => choice.value === value);
    if (known) {
        return known.label;
    }
    if (['role', 'channel'].includes(key)) {
        return `unknown ${key}`;
    }
    if (key === 'emoji') {
        return value.replace(/^<a?(:\w+:)\d+>$/, '$1');
    }
    return ['user', 'choice', 'playlist'].includes(key) ? value : typedText(value);
}

/** Numbers look as they do in the game's messages, with up to three decimals. */
function rounded(value) {
    if (Array.isArray(value)) {
        return value.map(rounded);
    }
    return typeof value === 'number' ? Number(value.toFixed(3)) || 0 : value;
}

function namedValues(game, results, guildChoices) {
    const form = { settings: [], vars: [], named: [], ...game };
    return form.named.map(({ name }) => {
        const { value, problem } = results[name];
        const text = problem ?? valueText(rounded(value), slotType(form, { named: name }), guildChoices);
        return { name, label: name, text };
    });
}

/**
 * A running game's current values, grouped into settings, vars and named values.
 * `results` has the value of each named value, or why it has none.
 */
export const currentValues = (state, results, guildChoices) =>
    [
        ...Object.values(valueKinds).map(({ label, list }) => ({
            label,
            values: state.game[list].map((item) => ({
                name: item.name,
                label: valueLabel(item),
                text: valueText(rounded(state[list][item.name]), item.type, guildChoices),
            })),
        })),
        { label: namedKinds.named.label, values: namedValues(state.game, results, guildChoices) },
    ].filter(({ values }) => values.length > 0);
