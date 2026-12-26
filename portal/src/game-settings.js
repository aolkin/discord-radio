import { typedProblem, valueKinds, valueTypes } from './game-editor-model.js';
import { valueText } from './game-editor-review.js';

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
    (game.settings ?? []).every(({ name, type }) => typedProblem(settings[name], type) === '');

export function valueLabel({ name, type }) {
    const { unit } = valueTypes[type];
    return unit ? `${name} (${unit})` : name;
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
