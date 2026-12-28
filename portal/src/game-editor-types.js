export const typeKey = (type) => (typeof type === 'string' ? type : Object.keys(type)[0]);

export const isList = (type) => typeKey(type) === 'list';

export const singleType = (type) => (isList(type) ? type.list : type);

export const isNumeric = (type) => ['number', 'duration'].includes(typeKey(type));

const isTextual = (type) => ['text', 'choice', 'emoji'].includes(typeKey(type));

export const isGuildType = (type) => ['user', 'role', 'channel'].includes(typeKey(singleType(type)));

const isAnyList = (type) => typeKey(type) === 'list_of';

export const takesTyped = (type) => !isGuildType(type) && !isAnyList(type) && typeKey(singleType(type)) !== 'time';

export const typedAs = (expected) => (expected === 'text_or_list' ? 'text' : expected);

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

const detailLabels = { message: 'Message', dialogue: 'Player', settings_changed: 'Settings change' };

export const messageDetails = {
    text: { name: 'message text', on: ['message', 'dialogue'], type: 'text' },
    author: { name: 'message author', on: ['message', 'dialogue'], type: 'user' },
    mentions: { name: 'message mentions', on: ['message'], type: { list: 'user' } },
    replies_to_bot: { name: 'replies to the bot', on: ['message'], type: 'yes_no' },
    changed_setting: { name: 'changed setting', on: ['settings_changed'] },
};

export const changedSetting = { message: 'changed_setting' };

const detailType = (form, name) => messageDetails[name].type ?? { choice: form.settings.map((item) => item.name) };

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

export const namedKinds = {
    ...valueKinds,
    named: { list: 'named', start: 'formula', startLabel: 'Formula', label: 'Named values' },
};

const numbers = { result: 'number', wants: () => ['number', 'number'] };

export const operations = {
    count: { label: 'count of a list', parts: ['count of', 0], result: 'number', wants: () => [{ list_of: null }] },
    lower: {
        label: 'trimmed and lowercased',
        parts: [0, 'trimmed and lowercased'],
        result: 'text',
        wants: () => ['text'],
    },
    equals: {
        label: 'equals',
        parts: [0, 'equals', 1],
        result: 'yes_no',
        wants: ([left], typeOf) => [null, left ? typeOf(left) : null],
    },
    contains: {
        label: 'contains',
        parts: [0, 'contains', 1],
        result: 'yes_no',
        wants([left], typeOf) {
            const type = left ? typeOf(left) : null;
            return ['text_or_list', type && singleType(type)];
        },
    },
    plus: { label: 'plus', parts: [0, 'plus', 1], ...numbers },
    minus: { label: 'minus', parts: [0, 'minus', 1], ...numbers },
    times: { label: 'times', parts: [0, 'times', 1], ...numbers },
    divide: { label: 'divided by', parts: [0, 'divided by', 1], ...numbers },
    seconds_since: {
        label: 'seconds since',
        parts: ['seconds since', 0],
        result: 'number',
        wants: () => ['time'],
    },
    item: {
        label: 'item N of a list',
        parts: ['item', 0, 'of', 1],
        resultOf([, list], typeOf) {
            const type = typeOf(list);
            return type && isList(type) ? type.list : null;
        },
        wants: (_args, _typeOf, expected) => ['number', { list_of: expected === 'text_or_list' ? 'text' : expected }],
    },
    if: {
        label: 'if … then … else',
        parts: ['if', 0, 'then', 1, 'else', 2],
        resultOf: ([, yes], typeOf) => typeOf(yes),
        wants([, yes], typeOf, expected) {
            const isWide = expected === null || expected === 'text_or_list' || isAnyList(expected);
            return ['yes_no', expected, isWide ? yes && typeOf(yes) : expected];
        },
    },
};

export const formulaDepth = 3;

export const startOf = (type) => (takesTyped(type) ? blankValue(type) : null);

const findValue = (form, kind, name) => form[namedKinds[kind].list].find((item) => item.name === name);

const slotSource = (slot = 'none') => (typeof slot === 'string' ? [slot] : Object.entries(slot)[0]);

export const slotKey = (slot) => {
    const [kind, name] = slotSource(slot);
    return ['value', 'formula', 'script'].includes(kind) || name === undefined ? kind : `${kind}:${name}`;
};

export const typedOptions = (expected) =>
    expected === null
        ? ['text', 'number', 'yes_no'].map((type) => ({
              value: `value:${type}`,
              label: `typed ${valueTypes[type].label}…`,
          }))
        : [{ value: 'value', label: 'typed value…' }];

export const typedOption = (slot, expected) => (expected === null ? `value:${typeOfTyped(slot.value)}` : 'value');

export function slotFromKey(key, expected) {
    if (key === 'value') {
        const type = typedAs(expected) ?? 'text';
        return { value: isAnyList(type) ? null : blankValue(type) };
    }
    if (key.startsWith('value:')) {
        return { value: blankValue(key.slice('value:'.length)) };
    }
    if (key === 'now') {
        return key;
    }
    const split = key.indexOf(':');
    return { [key.slice(0, split)]: key.slice(split + 1) };
}

export function slotName(slot) {
    const [kind, name] = slotSource(slot);
    if (kind === 'message') {
        return messageDetails[name].name;
    }
    return typeof name === 'string' ? name : kind;
}

// Alpine reads an emptied number input as null.
const typeOfTyped = (value) =>
    value === null ? 'number' : ({ number: 'number', boolean: 'yes_no' }[typeof value] ?? 'text');

export function typedInput(value, type) {
    const followsValue = type === null || (isList(type) && !Array.isArray(value));
    return valueTypes[typeKey(followsValue ? typeOfTyped(value) : type)].input;
}

export function slotType(form, slot, inside = []) {
    const [kind, name] = slotSource(slot);
    const typeOf = (arg) => slotType(form, arg, inside);
    if (kind === 'value') {
        return typeOfTyped(name);
    }
    if (kind === 'now') {
        return 'time';
    }
    if (kind === 'formula') {
        const { result, resultOf } = operations[name.op];
        return result ?? resultOf(name.args, typeOf);
    }
    if (kind === 'script') {
        return name.returns;
    }
    if (kind === 'named') {
        const item = inside.includes(name) ? undefined : findValue(form, kind, name);
        return item ? slotType(form, item.formula, [...inside, name]) : null;
    }
    return kind === 'message' ? detailType(form, name) : (findValue(form, kind, name)?.type ?? null);
}

export const argTypes = (form, { op, args }, expected) =>
    operations[op].wants(args, (slot) => slotType(form, slot), expected);

// A quoted name in a script. The name is all there is between the brackets or before the comma.
// A match has what comes before the name and the name as it is written.
export const quotedAfter = (before) => new RegExp(`(${before}\\s*")((?:[^"\\\\]|\\\\.)*)(?="\\s*[\\],)])`, 'g');

export const readsInScript = {
    setting: [quotedAfter('\\bsettings\\[')],
    var: [quotedAfter('\\bvars\\['), quotedAfter('(?<!\\.)\\b(?:set|increase|add|remove|reset)\\(')],
    named: [quotedAfter('\\bnamed\\[')],
};

export const quoted = (name) => JSON.stringify(name).slice(1, -1);

const mentionsNamed = (code, name) =>
    /\bnamed\b/.test(code) &&
    (code.includes(`"${quoted(name)}"`) ||
        code.includes(`\`${name}\``) ||
        [...code.matchAll(/\bnamed\s*\??\.\s*(\w+)/g)].some(([, property]) => property === name));

export function scriptReads(form, code, found) {
    for (const item of form.named) {
        if (mentionsNamed(code, item.name)) {
            slotReads(form, { named: item.name }, found);
        }
    }
}

export function slotReads(form, slot, found = new Map()) {
    const [kind, name] = slotSource(slot);
    if (kind === 'formula') {
        for (const arg of name.args) {
            slotReads(form, arg, found);
        }
    } else if (kind === 'script') {
        scriptReads(form, name.code, found);
    } else if (kind !== 'value' && !found.has(slotKey(slot))) {
        found.set(slotKey(slot), [kind, name]);
        const item = kind === 'named' && findValue(form, kind, name);
        if (item) {
            slotReads(form, item.formula, found);
        }
    }
    return found;
}

const hasDetails = (form, on, slot) =>
    [...slotReads(form, slot).values()].every(
        ([kind, name]) => kind !== 'message' || messageDetails[name].on.includes(on),
    );

const readsNamed = (form, slot, name) => slotReads(form, slot).has(slotKey({ named: name }));

const sameType = (one, other) => JSON.stringify(one) === JSON.stringify(other);

const typeFits = (expected, type) =>
    expected === null ||
    (expected === 'text_or_list' && (type === 'text' || isList(type))) ||
    (isAnyList(expected) && isList(type) && typeFits(expected.list_of, type.list)) ||
    sameType(type, expected) ||
    (isNumeric(type) && isNumeric(expected)) ||
    (isTextual(type) && isTextual(expected));

export const isCustomEmoji = (value) => /^<a?:\w+:\d+>$/.test(value ?? '');

export function typedFits(value, type) {
    if (type === null) {
        return value !== null && !Array.isArray(value);
    }
    if (isList(type)) {
        return Array.isArray(value) && value.every((item) => item !== null && typedFits(item, type.list));
    }
    const { json, empty } = valueTypes[typeKey(type)];
    return (value === null && empty) || (typeof value === json && (type.choice?.includes(value) ?? true));
}

export function slotFits(form, on, slot, expected) {
    const [kind, value] = slotSource(slot);
    if (kind === 'value') {
        return (expected === null || takesTyped(expected)) && typedFits(value, typedAs(expected));
    }
    const type = slotType(form, slot);
    if (kind === 'formula') {
        return type === null || value.op === 'if' || typeFits(expected, type);
    }
    return type !== null && typeFits(expected, type) && hasDetails(form, on, slot);
}

export const optionLabel = (name, type) => `${name} · ${typeLabel(type)}`;

const valueOptions = (form, kind, expected) =>
    form[valueKinds[kind].list]
        .filter((item) => typeFits(expected, item.type))
        .map((item) => ({ value: slotKey({ [kind]: item.name }), label: optionLabel(item.name, item.type) }));

const namedOptions = (form, on, expected, inside) =>
    form.named
        .map(({ name }) => ({ name, slot: { named: name } }))
        .filter(({ slot }) => slotFits(form, on, slot, expected) && !(inside && readsNamed(form, slot, inside.name)))
        .map(({ name, slot }) => ({ value: slotKey(slot), label: optionLabel(name, slotType(form, slot)) }));

export function slotGroups(form, on, expected, inside) {
    const details = Object.keys(messageDetails).filter((name) => messageDetails[name].on.includes(on));
    const groups = [
        { label: 'Time', options: expected === 'time' ? [{ value: 'now', label: 'now' }] : [] },
        ...Object.entries(valueKinds).map(([kind, { label }]) => ({
            label,
            options: valueOptions(form, kind, expected),
        })),
        { label: namedKinds.named.label, options: namedOptions(form, on, expected, inside) },
        {
            label: detailLabels[on],
            options: details
                .map((key) => ({ slot: { message: key }, type: detailType(form, key) }))
                .filter(({ type }) => typeFits(expected, type))
                .map(({ slot, type }) => ({ value: slotKey(slot), label: optionLabel(slotName(slot), type) })),
        },
    ];
    return groups.filter((group) => group.options.length > 0);
}

export function blankSlot(form, on, expected, passed = []) {
    if (expected === null || takesTyped(expected)) {
        return slotFromKey('value', expected);
    }
    const options = slotGroups(form, on, expected).flatMap((group) => group.options);
    const picks = options.filter(({ value }) => !value.startsWith('named:'));
    const pick = picks.find(({ value }) => !passed.includes(value)) ?? picks[0];
    return slotFromKey(pick?.value ?? 'value', expected);
}

export function settleFormula(form, on, formula, expected) {
    formula.args.forEach((arg, index) => {
        const type = argTypes(form, formula, expected)[index];
        if (!slotFits(form, on, arg, type)) {
            formula.args[index] = blankSlot(form, on, type);
        }
    });
}

export function blankFormula(form, on, expected, op, kept = []) {
    const formula = { op, args: [] };
    const count = operations[op].parts.filter((part) => typeof part === 'number').length;
    for (let index = 0; index < count; index++) {
        const type = argTypes(form, formula, expected)[index] ?? null;
        const slot = kept[index];
        formula.args.push(slot && slotFits(form, on, slot, type) ? slot : blankSlot(form, on, type, ['now']));
    }
    return formula;
}

export const operationOptions = (expected, current) =>
    Object.entries(operations)
        .filter(
            ([op, { result }]) =>
                op === current ||
                (result
                    ? typeFits(expected, result)
                    : op === 'if' || expected === null || !(isList(expected) || isAnyList(expected))),
        )
        .map(([value, { label }]) => ({ value, label }));

export function firstFormula(form, on, expected) {
    const formulas = operationOptions(expected).map(({ value }) => blankFormula(form, on, expected, value));
    const isFilledIn = (formula) =>
        argTypes(form, formula, expected).every((type, index) => slotFits(form, on, formula.args[index], type));
    return { formula: formulas.find(isFilledIn) ?? formulas[0] };
}

export const resultOptions = (expected, current) =>
    typeOptions('var')
        .map(({ label, options }) => ({
            label,
            options: options.filter(
                ({ value }) => typeFits(expected, typeFromOption(value)) || (current && value === typeOption(current)),
            ),
        }))
        .filter(({ options }) => options.length > 0);

export function setResultType({ script }, option) {
    script.returns = typeFromOption(option);
}

export function canBeNamed(form, slot, expected) {
    const type = slotType(form, slot);
    return type !== null && typeFits(expected, type);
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

export function typeFromOption(option) {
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
