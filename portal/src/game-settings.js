import { blankValue, isGuildType, isList, typedFits, typeKey, valueKinds, valueTypes } from './game-editor-types.js';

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

export const currentValues = (state, guildChoices) =>
    Object.values(valueKinds)
        .map(({ label, list }) => ({
            label,
            values: state.game[list].map((item) => ({
                name: item.name,
                label: valueLabel(item),
                text: valueText(state[list][item.name], item.type, guildChoices),
            })),
        }))
        .filter(({ values }) => values.length > 0);
