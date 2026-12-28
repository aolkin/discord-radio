export const isNumeric = (type) => type === 'number' || type === 'duration';

export const valueTypes = {
    text: { label: 'text', blank: '', input: 'text' },
    number: { label: 'number', blank: 0, input: 'number' },
    duration: { label: 'duration (s)', blank: 0, input: 'number', unit: 'seconds' },
    yes_no: { label: 'yes/no', blank: false, input: 'yes_no' },
};

export const messageDetails = {
    text: { name: 'message text', type: 'text' },
};

export const valueKinds = {
    setting: { list: 'settings', start: 'default', startLabel: 'Default', label: 'Settings' },
    var: { list: 'vars', start: 'initial', startLabel: 'Initial value', label: 'Vars' },
};

const findValue = (form, kind, name) => form[valueKinds[kind].list].find((item) => item.name === name);

const slotSource = (slot) => Object.entries(slot)[0];

export const slotKey = (slot) => ('value' in slot ? 'value' : slotSource(slot).join(':'));

export function slotFromKey(key, expected) {
    if (key === 'value') {
        return { value: valueTypes[expected ?? 'text'].blank };
    }
    const split = key.indexOf(':');
    return { [key.slice(0, split)]: key.slice(split + 1) };
}

const typeOfTyped = (value) => ({ number: 'number', boolean: 'yes_no' })[typeof value] ?? 'text';

export const typedInput = (value, type) => valueTypes[type ?? typeOfTyped(value)].input;

export function slotType(form, slot) {
    const [kind, name] = slotSource(slot);
    if (kind === 'value') {
        return typeOfTyped(name);
    }
    return (kind === 'message' ? messageDetails[name].type : findValue(form, kind, name)?.type) ?? null;
}

export const typeFits = (expected, type) =>
    type !== null && (expected === null || type === expected || (isNumeric(type) && isNumeric(expected)));

export const typedFits = (value, expected) => typeFits(expected, typeOfTyped(value));

export const slotFits = (form, on, slot, expected) =>
    typeFits(expected, slotType(form, slot)) && (!('message' in slot) || on === 'message');

export const optionLabel = (name, type) => `${name} · ${valueTypes[type].label}`;

const valueOptions = (form, kind, expected) =>
    form[valueKinds[kind].list]
        .filter((item) => typeFits(expected, item.type))
        .map((item) => ({ value: slotKey({ [kind]: item.name }), label: optionLabel(item.name, item.type) }));

export function slotGroups(form, on, expected) {
    const details = on === 'message' ? Object.entries(messageDetails) : [];
    const groups = [
        ...Object.entries(valueKinds).map(([kind, { label }]) => ({
            label,
            options: valueOptions(form, kind, expected),
        })),
        {
            label: 'Message',
            options: details
                .filter(([, detail]) => typeFits(expected, detail.type))
                .map(([key, { name, type }]) => ({ value: slotKey({ message: key }), label: optionLabel(name, type) })),
        },
    ];
    return groups.filter((group) => group.options.length > 0);
}

export const blankSlot = (form, action, field) =>
    field.blank === undefined ? slotFromKey('value', field.type(form, action)) : { value: field.blank };

export function retypeValue(kind, item, type) {
    const { start } = valueKinds[kind];
    item.type = type;
    if (!typedFits(item[start], type)) {
        item[start] = valueTypes[type].blank;
    }
}
