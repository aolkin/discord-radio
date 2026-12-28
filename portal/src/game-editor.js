import { addValue, rejectedNames, removeValue, typeName } from './game-editor-names.js';
import {
    actionFields,
    actionOptions,
    actionTypes,
    addOption,
    addValue,
    argTypes,
    blankAction,
    blankCondition,
    blankFormula,
    blankGame,
    blankRule,
    blankValue,
    canBeNamed,
    choiceOptions,
    comparisonOptions,
    firstFormula,
    formulaDepth,
    gameFromServer,
    gameToServer,
    rightType,
    settleAction,
    settleCondition,
    triggerLabels,
    varOptions,
} from './game-editor-rules.js';
import {
    addOption,
    blankValue,
    choiceOptions,
    isCustomEmoji,
    mentionedNamed,
    nameAllowed,
    namedKinds,
    operationOptions,
    operations,
    rejectedNames,
    removeOption,
    renameOption,
    retypeValue,
    rightType,
    saveAsNamed,
    settleAction,
    settleCondition,
    settleFormula,
    slotFromKey,
    slotGroups,
    slotKey,
    slotName,
    takesTyped,
    triggerLabels,
    typedAs,
    typedFits,
    typedInput,
    typedOption,
    typedOptions,
    typeKey,
    typeOption,
    typeOptions,
    unusedNamed,
    valueKinds,
} from './game-editor-types.js';
import { valueText } from './game-settings.js';
import { registryEditor } from './registry-editor.js';

const reviewField = (key, label) => ({ key, label, optional: true });

const blocks = (form) => [
    ...Object.values(namedKinds).flatMap(({ list, start, label: title, startLabel }) =>
        form[list].map((row, index) => ({
            row,
            fields: [reviewField('name', 'Name'), reviewField('type', 'Type'), reviewField(start, startLabel)].filter(
                ({ key }) => key in row,
            ),
            title: `${title}: ${row.name}`,
            path: [list, index],
        })),
    ),
    ...form.triggers.flatMap((trigger, index) => {
        const title = `When ${triggerLabels[trigger.on]}`;
        const path = ['triggers', index];
        return [
            { row: trigger, fields: [], title, path },
            ...trigger.rules.map((row, ruleIndex) => ({
                row,
                fields: [],
                title: `${title}, rule ${ruleIndex + 1}`,
                path: [...path, 'rules', ruleIndex],
            })),
        ];
    }),
];

const formErrors = (form) =>
    rejectedNames(form).map(({ name }) => `The new name of '${name}' must be unused and not empty, without braces`);

const rowKeys = new WeakMap();
let lastRowKey = 0;

/** The formula as it reads in the editor. A formula in one of its slots is in brackets. */
const formulaText = ({ formula: { op, args } }) =>
    operations[op].parts.map((part) => (typeof part === 'string' ? part : slotText(args[part]))).join(' ');

function slotText(slot) {
    const key = slotKey(slot);
    if (key === 'formula') {
        return `(${formulaText(slot)})`;
    }
    return key === 'value' ? valueText(slot.value, 'text') : slotName(slot);
}

const gameEditor = registryEditor({
    path: '/api/games',
    prefix: 'game',
    nameInput: 'game-editor-name',
    list: 'gameNames',
    kind: 'games',
    label: 'game',
    toForm: gameFromServer,
    toBody: gameToServer,
    blankForm: blankGame,
    blocks,
    formErrors,
    copyErrors: formErrors,
});

const withPicked = (options, value, name) =>
    options.some((option) => option.value === value) ? options : [{ value, label: `${name} (not found)` }, ...options];

const parts = {
    gameValue: (valueAt) => ({
        valueAt,

        typedInput() {
            const { owner, key, type } = this.valueAt();
            return typedInput(owner[key], type);
        },

        typedFits() {
            const { owner, key, type } = this.valueAt();
            return typedFits(owner[key], type);
        },

        typedValue() {
            const { owner, key } = this.valueAt();
            return owner[key];
        },

        setTyped(text) {
            const { owner, key } = this.valueAt();
            owner[key] = text === '' ? null : text;
        },

        pickOptions() {
            const { type } = this.valueAt();
            const kind = typeKey(type);
            const value = this.typedValue();
            const names = { choice: choiceOptions(type), playlist: this.playlists }[kind];
            const options = names?.map((name) => ({ value: name, label: name })) ?? this.guildChoices[kind];
            if (kind === 'playlist') {
                return withPicked([{ value: '', label: '(none)' }, ...options], value ?? '', value);
            }
            return value === null
                ? [{ value: '', label: `Choose a ${kind}` }, ...options]
                : withPicked(options, value, valueText(value, type));
        },

        emojiOptions() {
            const value = this.typedValue();
            const options = this.valueAt().placed ? this.guildChoices.emoji : [];
            return isCustomEmoji(value) ? withPicked(options, value, valueText(value, 'emoji')) : options;
        },

        hasCustomEmoji() {
            return isCustomEmoji(this.typedValue());
        },

        itemAt(index) {
            const { type, label, placed } = this.valueAt();
            return {
                owner: this.typedValue(),
                key: index,
                type: type.list,
                label: `${label}, item ${index + 1}`,
                placed,
            };
        },

        addItem(button) {
            this.typedValue().push(blankValue(this.valueAt().type.list));
            this.$nextTick(() => button.previousElementSibling.lastElementChild.querySelector('input, select').focus());
        },

        removeItem(index) {
            this.typedValue().splice(index, 1);
        },
    }),

    // slotAt() returns { owner, key, on, expected, typed, label, changed, depth, inside }.
    // `depth` counts the formulas around the slot, and `inside` is the named value it is part of.
    gameSlot: (slotAt) => ({
        slotAt,
        namedOpen: false,
        // The name being typed for the slot's formula, or null.
        naming: null,

        slot() {
            const { owner, key } = this.slotAt();
            return owner[key];
        },

        slotKey() {
            return slotKey(this.slot());
        },

        slotTyped() {
            const { typed, expected } = this.slotAt();
            return (typed || this.slotKey() === 'value') && (expected === null || takesTyped(expected));
        },

        typedOptions() {
            return typedOptions(this.slotAt().expected);
        },

        typedPicked(option) {
            return this.slotKey() === 'value' && typedOption(this.slot(), this.slotAt().expected) === option;
        },

        typedType() {
            return typedAs(this.slotAt().expected);
        },

        slotFormulaOffered() {
            return (this.slotAt().depth ?? 0) < formulaDepth || this.slotKey() === 'formula';
        },

        formulaAt() {
            const { on, expected, label, changed, depth = 0, inside } = this.slotAt();
            return { formula: this.slot().formula, on, expected, label, changed, inside, depth: depth + 1 };
        },

        slotNamed() {
            const { named } = this.slot();
            return this.gameForm.named.find((item) => item.name === named) ?? null;
        },

        namedFormulaAt() {
            const inside = this.slotNamed();
            const { on } = this.slotAt();
            return { formula: inside.formula.formula, on, expected: null, label: inside.name, inside, depth: 1 };
        },

        canBeNamed() {
            return canBeNamed(this.gameForm, this.slot(), this.slotAt().expected);
        },

        namingAllowed() {
            return nameAllowed(this.gameForm, this.naming.trim());
        },

        saveNamed() {
            if (!this.namingAllowed()) {
                return;
            }
            const { owner, key } = this.slotAt();
            saveAsNamed(this.gameForm, owner, key, this.naming.trim());
            this.closeNaming();
        },

        closeNaming() {
            const root = this.$root;
            this.naming = null;
            this.$nextTick(() => root.querySelector('select').focus());
        },

        // True while the picker has no option for what the slot holds.
        slotUnpicked() {
            const key = this.slotKey();
            return (
                key !== 'formula' &&
                !(key === 'value' && this.slotTyped()) &&
                !this.slotGroups().some(({ options }) => options.some(({ value }) => value === key))
            );
        },

        slotGroups() {
            const { on, expected, inside } = this.slotAt();
            return slotGroups(this.gameForm, on, expected, inside);
        },

        pickSlot(picked) {
            const { owner, key, on, expected, changed } = this.slotAt();
            owner[key] =
                picked === 'formula' ? firstFormula(this.gameForm, on, expected) : slotFromKey(picked, expected);
            changed?.();
        },
    }),

    // place() returns { formula, on, expected, label, changed, depth, inside }.
    gameFormula: (place) => ({
        place,

        parts() {
            const { op } = this.place().formula;
            return operations[op].parts.map((part, index) => ({
                key: `${op} ${index}`,
                word: typeof part === 'string' ? part : null,
                index: part,
            }));
        },

        operationOptions() {
            const { formula, expected } = this.place();
            return operationOptions(expected, formula.op);
        },

        setOperation(op) {
            const { formula, on, expected, changed } = this.place();
            Object.assign(formula, blankFormula(this.gameForm, on, expected, op, formula.args));
            changed?.();
        },

        argAt(index) {
            const { formula, on, expected, label, changed, depth, inside } = this.place();
            return {
                owner: formula.args,
                key: index,
                on,
                expected: argTypes(this.gameForm, formula, expected)[index],
                typed: true,
                label: `${label}, value ${index + 1}`,
                depth,
                inside,
                changed: () => {
                    settleFormula(this.gameForm, on, formula, expected);
                    changed?.();
                },
            };
        },
    }),

    // conditionAt() returns { condition, on, remove }.
    gameCondition: (conditionAt) => ({
        conditionAt,

        // Alpine calls a function that an attribute returns, so attributes cannot test `remove` directly.
        conditionRemovable() {
            return this.conditionAt().remove !== undefined;
        },

        condition() {
            return this.conditionAt().condition;
        },

        comparisonOptions() {
            return comparisonOptions(this.gameForm, this.condition());
        },

        setComparison(op) {
            this.condition().op = op;
            this.settleCondition();
        },

        settleCondition() {
            const { condition, on } = this.conditionAt();
            settleCondition(this.gameForm, on, condition);
        },

        rightType() {
            return rightType(this.gameForm, this.condition());
        },
    }),

    gameActions: (actionsAt) => ({
        actionsAt,

        actionOptions(action) {
            return actionOptions(this.gameForm, this.actionsAt().on, action.type);
        },

        actionFields(action) {
            return actionFields(this.actionsAt().on, action.type);
        },

        setActionType(index, type) {
            const { actions, on } = this.actionsAt();
            actions[index] = blankAction(this.gameForm, on, type);
        },

        mentionedIn(text) {
            return mentionedNamed(this.gameForm, text);
        },

        addAction() {
            const { actions, on } = this.actionsAt();
            actions.push(blankAction(this.gameForm, on, 'send'));
        },

        removeAction(index) {
            this.actionsAt().actions.splice(index, 1);
        },

        fieldType(action, field) {
            return field.type(this.gameForm, action);
        },

        varOptions(field) {
            return varOptions(this.gameForm, field);
        },

        setActionVar(action, name) {
            action.var = name;
            settleAction(this.gameForm, this.actionsAt().on, action);
        },
    }),
};

export function gameEditorState() {
    return {
        ...gameEditor.state(),
        ...gameEditor.methods,
        ...parts,
        gameValueKinds: Object.entries(valueKinds).map(([kind, spec]) => ({ kind, types: typeOptions(kind), ...spec })),
        gameTypeOption: typeOption,
        gameTakesTyped: takesTyped,
        gameChoiceOptions: choiceOptions,
        addGameOption: addOption,
        renameGameOption: renameOption,
        removeGameOption: removeOption,

        gameActionTypes: actionTypes,

        gameTriggerLabel(on) {
            return triggerLabels[on];
        },

        gameRowKey(row) {
            if (!rowKeys.has(row)) {
                lastRowKey += 1;
                rowKeys.set(row, lastRowKey);
            }
            return rowKeys.get(row);
        },

        nameGameValue(item, text) {
            typeName(this.gameForm, item, text);
        },

        unusedGameNamed() {
            return unusedNamed(this.gameForm).map((item) => ({
                item,
                text: `${item.name} = ${formulaText(item.formula)}`,
            }));
        },

        retypeGameValue(kind, item, type) {
            retypeValue(kind, item, type);
        },

        addGameValue(kind) {
            addValue(this.gameForm, kind);
        },

        removeGameValue(kind, item) {
            removeValue(this.gameForm, kind, item);
        },

        unusedGameTriggers() {
            return Object.entries(triggerLabels)
                .filter(([on]) => !this.gameForm.triggers.some((trigger) => trigger.on === on))
                .map(([value, label]) => ({ value, label }));
        },

        addGameTrigger(on) {
            this.gameForm.triggers.push({ on, rules: [] });
        },

        addGameRule(trigger) {
            trigger.rules.push(blankRule());
        },

        moveGameRule(trigger, index, step, button) {
            const [rule] = trigger.rules.splice(index, 1);
            trigger.rules.splice(index + step, 0, rule);
            this.$nextTick(() => {
                const target = button.disabled
                    ? [...button.parentElement.children].find((other) => !other.disabled)
                    : button;
                target.focus();
            });
        },

        newGameCondition(trigger) {
            return blankCondition(this.gameForm, trigger.on);
        },
    };
}
