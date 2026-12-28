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
} from './game-editor-types.js';

export const startingSettings = ({ settings }) =>
    Object.fromEntries(settings.map(({ name, type, default: start }) => [name, start ?? blankValue(type)]));

const isMissing = (value, type) => isGuildType(type) && (value === null || value.length === 0);

export const settingsFilledIn = ({ definition, settings }) =>
    definition.settings.every(({ name, type }) => !isMissing(settings[name], type) && typedFits(settings[name], type));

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

function rounded(value) {
    if (Array.isArray(value)) {
        return value.map(rounded);
    }
    return typeof value === 'number' ? Number(value.toFixed(3)) || 0 : value;
}

function namedValues({ game, named_results }, guildChoices) {
    return game.named.map(({ name }) => {
        const { value, problem } = named_results[name];
        const text = problem ?? valueText(rounded(value), slotType(game, { named: name }), guildChoices);
        return { name, label: name, text };
    });
}

export const declaredValues = (items, values, guildChoices) =>
    items.map((item) => ({
        name: item.name,
        label: valueLabel(item),
        text: valueText(rounded(values[item.name]), item.type, guildChoices),
    }));

export const valueGroups = (groups) => groups.filter(({ values }) => values.length > 0);

export const currentValues = (state, guildChoices) =>
    valueGroups([
        ...Object.values(valueKinds).map(({ label, list }) => ({
            label,
            values: declaredValues(state.game[list], state[list], guildChoices),
        })),
        { label: namedKinds.named.label, values: namedValues(state, guildChoices) },
    ]);
