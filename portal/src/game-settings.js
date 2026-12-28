import { typedFits, valueKinds, valueTypes } from './game-editor-types.js';

export const startingSettings = ({ settings }) =>
    Object.fromEntries(settings.map(({ name, type, default: start }) => [name, start ?? valueTypes[type].blank]));

export const settingsFilledIn = ({ game, settings }) =>
    game.settings.every(({ name, type }) => typedFits(settings[name], type));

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

export const currentValues = (state) =>
    Object.values(valueKinds)
        .map(({ label, list }) => ({
            label,
            values: state.game[list].map((item) => ({
                name: item.name,
                label: valueLabel(item),
                text: valueText(state[list][item.name]),
            })),
        }))
        .filter(({ values }) => values.length > 0);
