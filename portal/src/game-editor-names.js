import { blankValue, messageDetails, namedKinds, slotKey, slotReads, valueKinds } from './game-editor-types.js';

export function saveAsNamed(form, owner, key, name) {
    form.named.push({ name, formula: owner[key] });
    owner[key] = { named: name };
}

export function mentionedNamed(form, text) {
    const names = [...text.matchAll(braces)].map(([, inner]) => inner.trim());
    return form.named.filter(({ name }) => names.includes(name));
}

export function unusedNamed(form) {
    const found = new Map();
    const visit = (node) => {
        for (const [key, child] of Object.entries(node)) {
            if (key === 'named') {
                slotReads(form, { named: child }, found);
            } else if (key === 'text' && typeof child === 'string') {
                for (const [, inner] of child.matchAll(braces)) {
                    slotReads(form, { named: inner.trim() }, found);
                }
            } else if (child !== null && typeof child === 'object') {
                visit(child);
            }
        }
    };
    visit(form.triggers);
    return form.named.filter(({ name }) => !found.has(slotKey({ named: name })));
}

const braces = /\{([^}]*)\}/g;

const allValues = (form) => [...form.settings, ...form.vars, ...form.named];

export function nameAllowed(form, name, item) {
    const others = [...Object.values(messageDetails), ...allValues(form).filter((other) => other !== item)];
    return name !== '' && !/[{}]/.test(name) && !others.some((other) => other.name === name);
}

function renameReads(node, kind, from, to) {
    for (const [key, child] of Object.entries(node)) {
        if (key === kind && child === from) {
            node[key] = to;
        } else if (key === 'text' && typeof child === 'string') {
            node[key] = child.replace(braces, (whole, inner) => (inner.trim() === from ? `{${to}}` : whole));
        } else if (child !== null && typeof child === 'object') {
            renameReads(child, kind, from, to);
        }
    }
}

function renameValue(form, kind, item, to) {
    renameReads(form.triggers, kind, item.name, to);
    renameReads(form.named, kind, item.name, to);
    item.name = to;
}

export const rejectedNames = (form) => allValues(form).filter((item) => item.rejectedName !== undefined);

function settleNames(form) {
    for (const [kind, { list }] of Object.entries(namedKinds)) {
        for (const item of form[list]) {
            if (item.rejectedName !== undefined && nameAllowed(form, item.rejectedName, item)) {
                renameValue(form, kind, item, item.rejectedName);
                delete item.rejectedName;
            }
        }
    }
}

export function typeName(form, item, text) {
    item.rejectedName = text.trim();
    settleNames(form);
}

export function removeValue(form, kind, item) {
    const list = form[namedKinds[kind].list];
    list.splice(list.indexOf(item), 1);
    settleNames(form);
}

export function addValue(form, kind) {
    const taken = allValues(form).flatMap((item) => [item.name, item.rejectedName]);
    const base = `new ${kind}`;
    let name = base;
    for (let count = 2; taken.includes(name); count++) {
        name = `${base} ${count}`;
    }
    const type = kind === 'var' ? 'number' : 'text';
    const { list, start } = valueKinds[kind];
    form[list].push({ name, type, [start]: blankValue(type) });
}
