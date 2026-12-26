import {
    addTrigger,
    addValue,
    mentionedNamed,
    nameAllowed,
    rejectedNames,
    removeTrigger,
    removeValue,
    saveAsNamed,
    typeName,
    typeTimer,
    unusedNamed,
} from './game-editor-names.js';
import {
    actionFields,
    actionOptions,
    actionTypes,
    blankAction,
    blankCondition,
    blankGame,
    blankRule,
    commandOptions,
    comparisonOptions,
    fieldOwner,
    gameFromServer,
    gameToServer,
    hasPickers,
    isCustomEmoji,
    isScripted,
    rightType,
    settleAction,
    settleCondition,
    timerNames,
    triggerLabel,
    triggerLabels,
    varOptions,
} from './game-editor-rules.js';
import {
    addOption,
    argTypes,
    blankFormula,
    blankValue,
    canBeNamed,
    choiceOptions,
    firstFormula,
    formulaDepth,
    isCustomEmoji,
    namedKinds,
    operationOptions,
    operations,
    removeOption,
    renameOption,
    resultOptions,
    retypeValue,
    rightType,
    saveAsNamed,
    setResultType,
    settleAction,
    settleCondition,
    settleFormula,
    slotFromKey,
    slotGroups,
    slotKey,
    slotName,
    startHint,
    switchAction,
    switchCondition,
    switchFormula,
    takesTyped,
    typedAs,
    typedFits,
    typedInput,
    typedOption,
    typedOptions,
    typeKey,
    typeOption,
    typeOptions,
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
        const title = `When ${triggerLabel(trigger)}`;
        const path = ['triggers', index];
        return [
            { row: trigger, fields: 'timer' in trigger ? [reviewField('timer', 'Timer name')] : [], title, path },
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
    rejectedNames(form).map(({ name, timer }) =>
        timer === undefined
            ? `The new name of '${name}' must be unused and not empty, without braces`
            : `The new name of timer '${timer}' must be unused and not empty`,
    );

const rowKeys = new WeakMap();
let lastRowKey = 0;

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
            const { owner, key, type, control } = this.valueAt();
            return control?.options ? 'pick' : typedInput(owner[key], type);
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
            const { type, control } = this.valueAt();
            const kind = typeKey(type);
            const value = this.typedValue();
            if (control?.options) {
                const listed = control.options(this).map((name) => ({ value: name, label: name }));
                return value === '' ? [{ value: '', label: 'Choose…' }, ...listed] : withPicked(listed, value, value);
            }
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

    gameSlot: (slotAt) => ({
        slotAt,
        namedOpen: false,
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

        /** A formula is made of an operation or is a script. */
        slotIsFormula() {
            return ['formula', 'script'].includes(this.slotKey());
        },

        slotFormulaOffered() {
            return (this.slotAt().depth ?? 0) < formulaDepth || this.slotIsFormula();
        },

        formulaAt() {
            const { depth = 0, ...place } = this.slotAt();
            return { ...place, depth: depth + 1 };
        },

        slotNamed() {
            const named = this.slot()?.named;
            return this.gameForm.named.find((item) => item.name === named) ?? null;
        },

        namedFormulaAt() {
            const inside = this.slotNamed();
            const { on } = this.slotAt();
            return { owner: inside, key: 'formula', on, expected: null, label: inside.name, inside, depth: 1 };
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

        slotUnpicked() {
            const key = this.slotKey();
            return (
                !this.slotIsFormula() &&
                !(key === 'none' && this.slotAt().blankLabel !== undefined) &&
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
            if (picked === 'none') {
                delete owner[key];
            } else {
                owner[key] =
                    picked === 'formula' ? firstFormula(this.gameForm, on, expected) : slotFromKey(picked, expected);
            }
            changed?.();
        },
    }),

    // place() returns { owner, key, on, expected, label, changed, depth, inside }.
    gameFormula: (place) => ({
        place,

        /** The operation and its slots, or null when the formula is a script. */
        formula() {
            const { owner, key } = this.place();
            return owner[key].formula ?? null;
        },

        script() {
            const { owner, key } = this.place();
            return owner[key].script ?? null;
        },

        switchFormula() {
            const { owner, key, on, expected, changed } = this.place();
            switchFormula(this.gameForm, on, owner, key, expected);
            changed?.();
        },

        resultOptions() {
            return resultOptions(this.place().expected, this.script().returns);
        },

        resultPicked(option) {
            return typeOption(this.script().returns) === option;
        },

        setResultType(option) {
            const { owner, key, changed } = this.place();
            setResultType(owner[key], option);
            changed?.();
        },

        parts() {
            const { op } = this.formula();
            return operations[op].parts.map((part, index) => ({
                key: `${op} ${index}`,
                word: typeof part === 'string' ? part : null,
                index: part,
            }));
        },

        operationOptions() {
            return operationOptions(this.place().expected, this.formula().op);
        },

        setOperation(op) {
            const { on, expected, changed } = this.place();
            const formula = this.formula();
            Object.assign(formula, blankFormula(this.gameForm, on, expected, op, formula.args));
            changed?.();
        },

        argAt(index) {
            const { on, expected, label, changed, depth, inside } = this.place();
            const formula = this.formula();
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

    // conditionAt() returns { condition, owner, key, on, remove }. The condition is owner[key].
    gameCondition: (conditionAt) => ({
        conditionAt,

        // Alpine calls a function that an attribute returns, so attributes cannot test `remove` directly.
        conditionRemovable() {
            return this.conditionAt().remove !== undefined;
        },

        condition() {
            return this.conditionAt().condition;
        },

        conditionScripted() {
            return isScripted(this.condition());
        },

        conditionHasPickers() {
            const { condition, on } = this.conditionAt();
            return hasPickers(this.gameForm, on, condition);
        },

        switchCondition() {
            const { owner, key, on } = this.conditionAt();
            switchCondition(this.gameForm, on, owner, key);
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
            const { on, ifs } = this.actionsAt();
            return actionOptions(this.gameForm, on, action.type, ifs);
        },

        actionFields(action) {
            return actionFields(this.actionsAt().on, action);
        },

        actionLabel(action) {
            return actionTypes[action.type].label;
        },

        actionScripted: isScripted,

        switchAction(index) {
            const { actions, on } = this.actionsAt();
            switchAction(this.gameForm, on, actions, index);
        },

        setActionType(index, type) {
            const { actions, on } = this.actionsAt();
            actions[index] = blankAction(this.gameForm, on, type);
        },

        mentions(action, field) {
            const text = field.kind === 'message' ? action[field.key] : field.braces && action.fields[field.key]?.value;
            return mentionedNamed(this.gameForm, text || '');
        },

        setActionCommand(index, command) {
            const { actions, on } = this.actionsAt();
            const { delay } = actions[index];
            actions[index] = blankAction(this.gameForm, on, 'command', {
                command,
                fields: {},
                ...(delay && { delay }),
            });
        },

        fieldSlotAt(action, field) {
            return {
                owner: fieldOwner(action, field),
                key: field.key,
                on: this.actionsAt().on,
                expected: field.type(this.gameForm, action),
                typed: true,
                label: field.label,
                blankLabel: field.blankLabel,
                control: field.control,
            };
        },

        ifConditionAt(action) {
            return { condition: action.condition, owner: action, key: 'condition', on: this.actionsAt().on };
        },

        ifActionsAt(action) {
            const { on, ifs } = this.actionsAt();
            return { actions: action.actions, on, ifs: ifs + 1 };
        },

        addAction() {
            const { actions, on } = this.actionsAt();
            actions.push(blankAction(this.gameForm, on, 'send'));
        },

        removeAction(index) {
            this.actionsAt().actions.splice(index, 1);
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
        gameCommandOptions: commandOptions,
        gameTypeOption: typeOption,
        gameTakesTyped: takesTyped,
        gameChoiceOptions: choiceOptions,
        addGameOption: addOption,
        renameGameOption: renameOption,
        removeGameOption: removeOption,

        gameActionTypes: actionTypes,
        gameTriggerLabels: triggerLabels,
        gameTriggerLabel: triggerLabel,

        gameTimerNames() {
            return timerNames(this.gameForm);
        },

        nameGameTimer(trigger, text) {
            typeTimer(this.gameForm, trigger, text);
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
                text: `${item.name} = ${isScripted(item.formula) ? 'script' : formulaText(item.formula)}`,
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
                .filter(([on]) => on === 'timer' || !this.gameForm.triggers.some((trigger) => trigger.on === on))
                .map(([value, label]) => ({ value, label }));
        },

        addGameTrigger(on) {
            addTrigger(this.gameForm, on);
        },

        removeGameTrigger(trigger) {
            removeTrigger(this.gameForm, trigger);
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
