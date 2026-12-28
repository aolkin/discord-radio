export const typeKey = (type) => (typeof type === 'string' ? type : Object.keys(type)[0]);

export const isList = (type) => typeKey(type) === 'list';

export const singleType = (type) => (isList(type) ? type.list : type);

export const isNumeric = (type) => ['number', 'duration'].includes(typeKey(type));

const isTextual = (type) => ['text', 'choice', 'emoji'].includes(typeKey(type));

export const isGuildType = (type) => ['user', 'role', 'channel'].includes(typeKey(singleType(type)));

export const takesTyped = (type) => !isGuildType(type) && typeKey(singleType(type)) !== 'time';

export const valueTypes = {
    text: { label: 'text', plural: 'text', blank: '', input: 'text', json: 'string' },
    number: { label: 'number', plural: 'numbers', blank: 0, input: 'number', json: 'number' },
    duration: {
        label: 'duration (s)',
        plural: 'durations (s)',
        blank: 0,
        input: 'number',
        json: 'number',
        unit: 'seconds',
    },
    yes_no: {
        label: 'yes/no',
        plural: 'yes/no values',
        blank: false,
        input: 'yes_no',
        json: 'boolean',
    },
    choice: { label: 'choice', plural: 'choices', input: 'pick', json: 'string' },
    time: { label: 'time', plural: 'times', blank: null, json: 'string', empty: true },
    user: { label: 'user', plural: 'users', blank: null, json: 'string', empty: true },
    role: { label: 'role', plural: 'roles', blank: null, input: 'pick', json: 'string', empty: true },
    channel: {
        label: 'channel',
        plural: 'channels',
        blank: null,
        input: 'pick',
        json: 'string',
        empty: true,
    },
    emoji: {
        label: 'emoji',
        plural: 'emoji',
        blank: null,
        input: 'emoji',
        json: 'string',
        empty: true,
    },
    playlist: {
        label: 'playlist',
        plural: 'playlists',
        blank: null,
        input: 'pick',
        json: 'string',
        empty: true,
    },
    list: { input: 'list' },
};

const typeLabel = (type) =>
    isList(type) ? `list of ${valueTypes[typeKey(type.list)].plural}` : valueTypes[typeKey(type)].label;

export function blankValue(type) {
    if (isList(type)) {
        return [];
    }
    return typeKey(type) === 'choice' ? (type.choice[0] ?? '') : valueTypes[type].blank;
}

export const messageDetails = {
    text: { name: 'message text', type: 'text' },
};

export const valueKinds = {
    setting: {
        list: 'settings',
        start: 'default',
        startLabel: 'Default',
        noStart: 'filled in on placement',
        without: ['time', 'user'],
        label: 'Settings',
    },
    var: {
        list: 'vars',
        start: 'initial',
        startLabel: 'Initial value',
        noStart: 'starts empty',
        without: ['choice'],
        label: 'Vars',
    },
};

export const startOf = (type) => (takesTyped(type) ? blankValue(type) : null);

const findValue = (form, kind, name) => form[valueKinds[kind].list].find((item) => item.name === name);

const slotSource = (slot) => (typeof slot === 'string' ? [slot] : Object.entries(slot)[0]);

const isTyped = (slot) => slotSource(slot)[0] === 'value';

export const slotKey = (slot) => (isTyped(slot) ? 'value' : slotSource(slot).join(':'));

export function slotFromKey(key, expected) {
    if (key === 'value') {
        return { value: blankValue(expected ?? 'text') };
    }
    if (key === 'now') {
        return key;
    }
    const split = key.indexOf(':');
    return { [key.slice(0, split)]: key.slice(split + 1) };
}

const typeOfTyped = (value) => ({ number: 'number', boolean: 'yes_no' })[typeof value] ?? 'text';

export function typedInput(value, type) {
    const followsValue = type === null || (isList(type) && !Array.isArray(value));
    return valueTypes[typeKey(followsValue ? typeOfTyped(value) : type)].input;
}

export function slotType(form, slot) {
    const [kind, name] = slotSource(slot);
    if (kind === 'value') {
        return typeOfTyped(name);
    }
    if (kind === 'now') {
        return 'time';
    }
    return (kind === 'message' ? messageDetails[name].type : findValue(form, kind, name)?.type) ?? null;
}

const sameType = (one, other) => JSON.stringify(one) === JSON.stringify(other);

const typeFits = (expected, type) =>
    expected === null ||
    sameType(type, expected) ||
    (isNumeric(type) && isNumeric(expected)) ||
    (isTextual(type) && isTextual(expected));

export const isCustomEmoji = (value) => /^<a?:\w+:\d+>$/.test(value ?? '');

export function typedFits(value, type) {
    if (type === null) {
        return true;
    }
    if (isList(type)) {
        return Array.isArray(value) && value.every((item) => item !== null && typedFits(item, type.list));
    }
    const { json, empty } = valueTypes[typeKey(type)];
    return (value === null && empty) || (typeof value === json && (type.choice?.includes(value) ?? true));
}

export function slotFits(form, on, slot, expected) {
    const [kind, name] = slotSource(slot);
    if (kind === 'value') {
        return (expected === null || takesTyped(expected)) && typedFits(name, expected);
    }
    const type = slotType(form, slot);
    return type !== null && typeFits(expected, type) && (kind !== 'message' || on === 'message');
}

export const optionLabel = (name, type) => `${name} · ${typeLabel(type)}`;

const valueOptions = (form, kind, expected) =>
    form[valueKinds[kind].list]
        .filter((item) => typeFits(expected, item.type))
        .map((item) => ({ value: slotKey({ [kind]: item.name }), label: optionLabel(item.name, item.type) }));

export function slotGroups(form, on, expected) {
    const details = on === 'message' ? Object.entries(messageDetails) : [];
    const groups = [
        { label: 'Time', options: expected === 'time' ? [{ value: 'now', label: 'now' }] : [] },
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

export function blankSlot(form, on, expected) {
    const pick = expected === null || takesTyped(expected) ? null : slotGroups(form, on, expected)[0]?.options[0];
    return slotFromKey(pick?.value ?? 'value', expected);
}

export function typeOptions(kind) {
    const keys = Object.keys(valueTypes).filter((key) => key !== 'list' && !valueKinds[kind].without.includes(key));
    return [
        { label: 'One value', options: keys.map((key) => ({ value: key, label: valueTypes[key].label })) },
        {
            label: 'List',
            options: keys.map((key) => ({ value: `list:${key}`, label: `list of ${valueTypes[key].plural}` })),
        },
    ];
}

export const typeOption = (type) => (isList(type) ? `list:${typeKey(type.list)}` : typeKey(type));

function typeFromOption(option) {
    const [first, item] = option.split(':');
    if (first === 'list') {
        return { list: typeFromOption(item) };
    }
    return first === 'choice' ? { choice: ['option 1'] } : first;
}

export function retypeValue(kind, item, option) {
    const { start } = valueKinds[kind];
    const type = typeFromOption(option);
    const value = item[start];
    const kept = value !== null && value !== '' && takesTyped(type) && typedFits(value, type);
    item.type = type;
    item[start] = kept ? value : startOf(type);
}

function changeOptions(setting, options, follow) {
    singleType(setting.type).choice = options;
    setting.default = isList(setting.type)
        ? setting.default.flatMap((item) => follow(item) ?? [])
        : follow(setting.default);
}

export const choiceOptions = (type) => singleType(type).choice ?? null;

export function addOption(setting) {
    const options = choiceOptions(setting.type);
    let count = options.length + 1;
    while (options.includes(`option ${count}`)) {
        count++;
    }
    changeOptions(setting, [...options, `option ${count}`], (item) => item);
}

export function renameOption(setting, index, text) {
    const options = choiceOptions(setting.type);
    const follow = (item) => (options.indexOf(item) === index ? text.trim() : item);
    changeOptions(setting, options.with(index, text.trim()), follow);
}

export function removeOption(setting, index) {
    const options = choiceOptions(setting.type);
    const rest = options.toSpliced(index, 1);
    const fallback = isList(setting.type) ? null : (rest[0] ?? '');
    changeOptions(setting, rest, (item) => (item === options[index] ? fallback : item));
}
