import { blankValue, isGuildType, isList, typedFits, typeKey, valueKinds, valueTypes } from './game-editor-model.js';

const clone = (value) => JSON.parse(JSON.stringify(value));

/** A settings form: the game and a value for each of its settings, from `current` or else the default. */
export function settingsForm(game, current = {}) {
    const given = new Map(Object.entries(current));
    const values = (game.settings ?? []).map(({ name, type, default: start }) => [
        name,
        clone(given.has(name) ? given.get(name) : (start ?? blankValue(type))),
    ]);
    return { game, settings: Object.fromEntries(values) };
}

const isMissing = (value, type) => isGuildType(type) && (value === null || value.length === 0);

export const settingsFilledIn = ({ game, settings }) =>
    (game.settings ?? []).every(
        ({ name, type }) => !isMissing(settings[name], type) && typedFits(settings[name], type),
    );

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

/** A stored value in words. `guildChoices` has the names of the guild's channels, roles and emoji. */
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

/** A running game's current values, grouped into settings and vars. */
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
