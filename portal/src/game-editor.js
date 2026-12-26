import {
    actionFields,
    actionOptions,
    actionTypes,
    addValue,
    blankAction,
    blankCondition,
    blankGame,
    blankRule,
    comparisonOptions,
    comparisonProblem,
    fieldProblem,
    gameFromServer,
    gameProblems,
    gameToServer,
    nameProblem,
    removeValue,
    retypeValue,
    rightType,
    settleAction,
    settleCondition,
    slotFromKey,
    slotGroups,
    slotKey,
    slotProblem,
    triggerLabels,
    typedProblem,
    typeName,
    valueKinds,
    valueTypes,
    varOptions,
} from './game-editor-model.js';
import { gameReview } from './game-editor-review.js';
import { registryEditor } from './registry-editor.js';

const shownProblems = 3;

function formErrors(form) {
    const problems = gameProblems(form);
    const hidden = problems.length - shownProblems;
    return hidden > 0 ? [...problems.slice(0, shownProblems), `Marked below: ${hidden} more`] : problems;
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
    review: gameReview,
    formErrors,
});

// The parts below back the templates in edit-games-parts.html. Each takes a function
// that returns its place in the form, so that it follows rows that move or change.
const parts = {
    // valueAt() returns { owner, key, type, label }. A null type takes the value as it is.
    gameValue: (valueAt) => ({
        valueAt,

        typedKind() {
            const { owner, key, type } = this.valueAt();
            const kind = type ?? { number: 'number', boolean: 'yes_no' }[typeof owner[key]] ?? 'text';
            return kind === 'duration' ? 'number' : kind;
        },

        typedInvalid() {
            const { owner, key, type } = this.valueAt();
            return typedProblem(owner[key], type) !== '';
        },
    }),

    // slotAt() returns { owner, key, on, expected, typed, label, changed }.
    gameSlot: (slotAt) => ({
        slotAt,

        slot() {
            const { owner, key } = this.slotAt();
            return owner[key];
        },

        slotKey() {
            return slotKey(this.slot());
        },

        slotTyped() {
            return this.slotAt().typed || this.slotKey() === 'value';
        },

        slotGroups() {
            const { on, expected } = this.slotAt();
            return slotGroups(this.gameForm, on, expected, this.slot());
        },

        slotProblem() {
            const { on, expected } = this.slotAt();
            return slotProblem(this.gameForm, on, this.slot(), expected);
        },

        pickSlot(picked) {
            const { owner, key, expected, changed } = this.slotAt();
            owner[key] = slotFromKey(picked, expected);
            changed?.();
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

        comparisonProblem() {
            return comparisonProblem(this.gameForm, this.condition());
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

    // actionsAt() returns { actions, on }.
    gameActions: (actionsAt) => ({
        actionsAt,

        actionOptions(action) {
            return actionOptions(this.gameForm, this.actionsAt().on, action.type);
        },

        actionFields(action) {
            return actionFields(this.actionsAt().on, action.type);
        },

        actionLabel(action) {
            return actionTypes[action.type].label;
        },

        setActionType(index, type) {
            const { actions, on } = this.actionsAt();
            actions[index] = blankAction(this.gameForm, on, type);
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

        fieldProblem(action, field) {
            return fieldProblem(this.gameForm, this.actionsAt().on, action, field);
        },

        varOptions(action, field) {
            return varOptions(this.gameForm, this.fieldType(action, field), action[field.key]);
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
        gameValueKinds: Object.entries(valueKinds).map(([kind, spec]) => ({ kind, ...spec })),
        gameValueTypes: Object.entries(valueTypes).map(([value, { label }]) => ({ value, label })),

        gameTriggerLabel(on) {
            return triggerLabels[on];
        },

        gameNameProblem(item) {
            return nameProblem(this.gameForm, item);
        },

        nameGameValue(item, text) {
            typeName(this.gameForm, item, text);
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
