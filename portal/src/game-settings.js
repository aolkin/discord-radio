import { typedFits, valueKinds, valueTypes } from './game-editor-model.js';

/** A settings form: the game and a value for each of its settings, from `current` or else the default. */
export function settingsForm(game, current = {}) {
    const given = new Map(Object.entries(current));
    const values = (game.settings ?? []).map((setting) => [
        setting.name,
        given.get(setting.name) ?? setting.default ?? valueTypes[setting.type].blank,
    ]);
    return { game, settings: Object.fromEntries(values) };
}

export const settingsFilledIn = ({ game, settings }) =>
    (game.settings ?? []).every(({ name, type }) => typedFits(settings[name], type));

export function valueLabel({ name, type }) {
    const { unit } = valueTypes[type];
    return unit ? `${name} (${unit})` : name;
}

function valueText(value) {
    if (typeof value === 'boolean') {
        return value ? 'yes' : 'no';
    }
    if (value === '') {
        return '(empty)';
    }
    return typeof value === 'string' ? `"${value}"` : String(value);
}

/** A running game's current values, grouped into settings and vars. */
export const currentValues = (state) =>
    Object.values(valueKinds)
        .map(({ label, list }) => ({
            label,
            values: (state.game[list] ?? []).map((item) => ({
                name: item.name,
                label: valueLabel(item),
                text: valueText(state[list][item.name]),
            })),
        }))
        .filter(({ values }) => values.length > 0);
